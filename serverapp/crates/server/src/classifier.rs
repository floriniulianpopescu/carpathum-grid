//! Victim vs liar: classify pending anomalies once their neighbour window has closed.

use std::time::Duration;

use api::{AppState, RadarJob};
use chrono::{DateTime, Duration as Cd, Utc};
use domain::{EventClass, EventKind, NeighbourStats, Verdict, VesselEvent, WsEvent};
use futures_util::StreamExt;

use crate::pipeline::{clock_now, Clock};

pub async fn run(state: AppState, clock: Clock) {
    let mut tick = tokio::time::interval(Duration::from_secs(15));
    loop {
        tick.tick().await;
        let rules = state.rules();
        let cutoff = clock_now(&clock) - Cd::minutes(rules.neighbour_window_min + 2);
        if let Err(e) = classify_pending(&state, cutoff, 500).await {
            tracing::warn!(error = %e, "classification round failed");
        }
    }
}

/// Classify up to `limit` pending events that started before `cutoff`.
/// Returns how many were classified.
pub async fn classify_pending(state: &AppState, cutoff: DateTime<Utc>, limit: i64) -> anyhow::Result<usize> {
    let pending = state.store.pending_events(cutoff, limit).await?;
    let n = pending.len();
    futures_util::stream::iter(pending)
        .for_each_concurrent(4, |ev| async move {
            if let Err(e) = classify_one(state, ev).await {
                tracing::warn!(error = %e, "classify failed");
            }
        })
        .await;
    Ok(n)
}

async fn classify_one(state: &AppState, ev: VesselEvent) -> anyhow::Result<()> {
    let rules = state.rules();
    let w = Cd::minutes(rules.neighbour_window_min);
    let (n, a) = state.store.neighbour_counts(ev.mmsi, ev.lat, ev.lon, ev.started_at - w, ev.started_at + w, rules.neighbour_radius_km * 1000.0).await?;
    let jam = state.store.gpsjam_at(ev.started_at.date_naive(), ev.lat, ev.lon).await?;
    let stats = NeighbourStats {
        neighbours: n,
        affected: a,
        ratio: if n > 0 { a as f32 / n as f32 } else { 0.0 },
        gpsjam_pct_bad: jam,
        radius_km: rules.neighbour_radius_km as f32,
        window_min: rules.neighbour_window_min as i32,
    };
    let (class, reason) = engine::classify::classify(ev.kind, &ev.details, &stats, &rules);
    state.store.set_event_class(ev.id, class, &stats, &reason).await?;

    if let Some(mmsi) = ev.mmsi {
        let status = match (class, ev.kind) {
            (EventClass::Jammed, _) => Some(Verdict::Jammed),
            (EventClass::Suspicious, EventKind::Gap) => Some(Verdict::Dark),
            (EventClass::Suspicious, _) => Some(Verdict::Suspicious),
            _ => None,
        };
        if let Some(v) = status {
            state.live.raise_status(mmsi, v, ev.started_at);
        }
    }
    if class == EventClass::Suspicious {
        let _ = state.jobs.radar.try_send(RadarJob::Event(ev.id));
    }
    state.publish(WsEvent::EventClassified(VesselEvent { class, reason, neighbours: Some(stats), ..ev }));
    Ok(())
}
