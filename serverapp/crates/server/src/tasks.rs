//! Periodic background tasks.

use std::time::Duration;

use api::AppState;
use chrono::{Datelike, Duration as Cd, Utc};
use domain::WsEvent;

use crate::config::{Config, GpsjamSource};

/// Push changed live positions to WebSocket clients every 2 s.
pub async fn broadcast_positions(state: AppState) {
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    loop {
        tick.tick().await;
        if state.bus.receiver_count() == 0 {
            let _ = state.live.take_dirty();
            continue;
        }
        let dirty = state.live.take_dirty();
        for chunk in dirty.chunks(2000) {
            state.publish(WsEvent::Positions(chunk.to_vec()));
        }
    }
}

/// Partitions, retention and cache eviction, hourly.
pub async fn maintenance(state: AppState, cfg: Config) {
    let mut tick = tokio::time::interval(Duration::from_secs(3600));
    loop {
        tick.tick().await;
        let today = Utc::now().date_naive();
        if let Err(e) = state.store.ensure_partitions((-1..=2).map(|d| today + Cd::days(d))).await {
            tracing::error!(error = %e, "partition creation failed");
        }
        match state.store.run_retention(cfg.retention_raw_days, cfg.downsample_min, cfg.retention_ds_days).await {
            Ok(r) if !r.partitions_downsampled.is_empty() || r.ds_rows_deleted > 0 => tracing::info!(?r, "retention done"),
            Ok(_) => {}
            Err(e) => tracing::error!(error = %e, "retention failed"),
        }
        enforce_size_cap(&state, &cfg).await;
        state.live.evict(Cd::hours(24));
    }
}

/// Keep the last few days of GPSJam data, every 6 h.
pub async fn gpsjam(state: AppState, cfg: Config, http: reqwest::Client) {
    if cfg.gpsjam_source == GpsjamSource::None {
        return;
    }
    let mut tick = tokio::time::interval(Duration::from_secs(6 * 3600));
    loop {
        tick.tick().await;
        let today = Utc::now().date_naive();
        for back in 0..=4 {
            let day = today - Cd::days(back);
            match state.store.gpsjam_has_day(day).await {
                Ok(true) => continue,
                Ok(false) => {}
                Err(e) => {
                    tracing::warn!(error = %e, "gpsjam check failed");
                    continue;
                }
            }
            let cells = match cfg.gpsjam_source {
                GpsjamSource::Mock => {
                    Some(ingest::gpsjam::mock_day(&ingest::mock::MockWorld::area(), ingest::mock::JAM_CENTER, 60.0, day.num_days_from_ce() as u64))
                }
                GpsjamSource::Gpsjam => match ingest::gpsjam::fetch_day(&http, &cfg.gpsjam_base_url, day, &cfg.area).await {
                    Ok(c) => c,
                    Err(e) => {
                        tracing::warn!(error = %e, %day, "gpsjam download failed");
                        None
                    }
                },
                GpsjamSource::None => None,
            };
            let Some(cells) = cells else { continue };
            let rows: Vec<store::gpsjam::CellRow> =
                cells.into_iter().map(|c| store::gpsjam::CellRow { h3: c.h3, good: c.good, bad: c.bad, lat: c.lat, lon: c.lon }).collect();
            match state.store.upsert_gpsjam(day, &rows).await {
                Ok(n) => tracing::info!(%day, cells = n, "gpsjam day stored"),
                Err(e) => tracing::warn!(error = %e, "gpsjam store failed"),
            }
        }
    }
}

/// If the database outgrows its budget, downsample and drop the oldest raw day
/// (never the last 2 days, which neighbour checks need).
async fn enforce_size_cap(state: &AppState, cfg: &Config) {
    for _ in 0..30 {
        let size_mb = match state.store.db_size_bytes().await {
            Ok(b) => b / 1_048_576,
            Err(_) => return,
        };
        if size_mb <= cfg.db_max_size_mb {
            return;
        }
        let Ok(parts) = state.store.raw_partitions().await else { return };
        let today = Utc::now().date_naive();
        let Some(oldest) = parts.first().copied().filter(|d| (today - *d).num_days() > 2) else {
            tracing::error!(size_mb, cap = cfg.db_max_size_mb, "database over size cap and nothing left to drop");
            return;
        };
        let raw_days = (today - oldest).num_days() - 1;
        tracing::warn!(size_mb, cap = cfg.db_max_size_mb, %oldest, "database over size cap: dropping oldest raw day early");
        if let Err(e) = state.store.run_retention(raw_days, cfg.downsample_min, cfg.retention_ds_days).await {
            tracing::error!(error = %e, "early retention failed");
            return;
        }
    }
}
