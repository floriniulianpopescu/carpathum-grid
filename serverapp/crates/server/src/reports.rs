//! Build per-voyage screening reports.

use std::collections::BTreeSet;

use api::AppState;
use chrono::{Duration, Utc};
use domain::{BBox, EventClass, EventKind, ReportEvidence, WsEvent};
use engine::score::{score, EventFact, RadarFinding, ScoreInput};
use store::events::EventFilter;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::radar::{ais_position_at, check_at_pass, finding_for, Radar};

/// Radar passes to newly check per report.
const NEW_PASSES_PER_REPORT: usize = 3;

pub async fn run(state: AppState, radar: Radar, mut rx: mpsc::Receiver<Uuid>) {
    // Resume reports interrupted by a restart.
    match state.store.pending_report_ids().await {
        Ok(ids) => {
            for id in ids {
                process(&state, &radar, id).await;
            }
        }
        Err(e) => tracing::warn!(error = %e, "could not load pending reports"),
    }
    while let Some(id) = rx.recv().await {
        process(&state, &radar, id).await;
    }
}

async fn process(state: &AppState, radar: &Radar, id: Uuid) {
    let started = std::time::Instant::now();
    match build(state, radar, id).await {
        Ok(()) => tracing::info!(report = %id, ms = started.elapsed().as_millis() as u64, "report ready"),
        Err(e) => {
            tracing::error!(report = %id, error = %e, "report failed");
            let _ = state.store.fail_report(id, &e.to_string()).await;
        }
    }
}

async fn build(state: &AppState, radar: &Radar, id: Uuid) -> anyhow::Result<()> {
    let Some(report) = state.store.report(None, id).await? else { return Ok(()) };
    let (mmsi, from, to) = (report.mmsi, report.from, report.to);
    let rules = state.rules();

    let vessel = state.store.vessel(mmsi).await?;
    let positions = state.store.count_positions(mmsi, from, to).await?;
    let history = state.store.vessel_history(mmsi).await?;
    let filter = EventFilter { mmsi: Some(mmsi), from: Some(from), to: Some(to), limit: 5000, ..Default::default() };
    let events = state.store.query_events(&filter).await?;

    // ── radar evidence ──
    let mut check_ids: BTreeSet<Uuid> = events.iter().filter_map(|e| e.radar_check_id).collect();
    let mut radar_note = None;
    if radar.provider.enabled() && positions > 0 {
        let mut new_checks = 0;
        let mut chunk_end = to;
        // Walk back in 7-day chunks, newest first, until we have enough passes.
        while new_checks < NEW_PASSES_PER_REPORT && chunk_end > from {
            let chunk_start = (chunk_end - Duration::days(7)).max(from);
            let track = state.store.track(mmsi, chunk_start, chunk_end, 400).await?;
            if let Some(bbox) = track_bbox(&track) {
                match radar.provider.passes(&bbox, chunk_start, chunk_end).await {
                    Ok(passes) => {
                        for pass in passes {
                            if new_checks >= NEW_PASSES_PER_REPORT {
                                break;
                            }
                            let Some(pos) = ais_position_at(state, mmsi, pass.at).await? else { continue };
                            let out = check_at_pass(
                                state,
                                radar,
                                &pass,
                                pos,
                                Some(mmsi),
                                pass.at - Duration::minutes(1),
                                pass.at + Duration::minutes(1),
                                &format!("report {id}"),
                            )
                            .await?;
                            if check_ids.insert(out.check.id) {
                                new_checks += 1;
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "radar pass search failed");
                        radar_note = Some(format!("Radar search failed: {e}"));
                        break;
                    }
                }
            }
            chunk_end = chunk_start;
        }
    }
    let ids: Vec<Uuid> = check_ids.into_iter().collect();
    let checks = state.store.radar_checks(&ids).await?;
    let mut findings = Vec::with_capacity(checks.len());
    for c in &checks {
        findings.push(finding_for(state, c, mmsi).await?);
    }

    // Reload: radar may have added mismatch events.
    let events = state.store.query_events(&filter).await?;
    let facts: Vec<EventFact> = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::Gap | EventKind::Jump | EventKind::Freeze) && e.class != EventClass::Pending)
        .map(|e| EventFact { kind: e.kind, class: e.class })
        .collect();
    let scored = score(&ScoreInput { events: &facts, radar: &findings, past_violations: history.past_violations, positions_in_window: positions }, &rules);

    let passes_done = checks.iter().filter(|c| c.acquired_at.is_some()).count();
    let mut limits = vec![
        format!("Sentinel-1 gives snapshots every few days, not continuous coverage: {passes_done} radar pass(es) checked in this window."),
        "AIS comes from terrestrial receivers; coverage far offshore and in parts of the Black Sea is incomplete, so some gaps are coverage, not behaviour."
            .to_string(),
        "GPSJam interference maps are daily aggregates from aircraft, not exact times or sea-level measurements.".to_string(),
        "The radar detector is threshold-based: small craft can be missed and coastal clutter can create false targets.".to_string(),
        "This report supports due-diligence decisions; it is not a legal determination.".to_string(),
    ];
    if findings.iter().all(|f| *f == RadarFinding::NoData) {
        limits.insert(0, "No radar pass could verify the ship's reported position in this window.".into());
    }
    if let Some(n) = radar_note {
        limits.push(n);
    }
    if Utc::now() - to < Duration::hours(1) {
        limits.push("Anomalies from the last ~20 minutes may still be awaiting classification.".into());
    }

    let evidence = ReportEvidence { vessel, positions_in_window: positions, events, radar_checks: checks, history, data_limits: limits };
    state.store.complete_report(id, scored.verdict, scored.score, scored.level, &scored.explanation, &evidence).await?;
    state.publish(WsEvent::ReportReady { id, org_id: report.org_id, mmsi, verdict: Some(scored.verdict) });
    Ok(())
}

fn track_bbox(track: &[domain::TrackPoint]) -> Option<BBox> {
    let first = track.first()?;
    let mut b = BBox { min_lon: first.lon, min_lat: first.lat, max_lon: first.lon, max_lat: first.lat };
    for p in track {
        b.min_lon = b.min_lon.min(p.lon);
        b.min_lat = b.min_lat.min(p.lat);
        b.max_lon = b.max_lon.max(p.lon);
        b.max_lat = b.max_lat.max(p.lat);
    }
    let pad = 0.1;
    Some(BBox { min_lon: b.min_lon - pad, min_lat: b.min_lat - pad, max_lon: b.max_lon + pad, max_lat: b.max_lat + pad })
}
