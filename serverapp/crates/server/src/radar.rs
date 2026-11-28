//! Sentinel-1 checks: find a pass, look at the area, match targets with AIS,
//! and turn the result into evidence (dark targets, position mismatches).

use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
};

use api::{live::Counters, AppState, RadarJob};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use domain::{geo, BBox, EventClass, EventKind, Mmsi, RadarCheck, RadarCheckStatus, Verdict, VesselEvent, WsEvent};
use engine::{
    classify::describe,
    radar::{interpolate, match_detections},
    score::RadarFinding,
};
use ingest::radar::{Pass, RadarProvider};
use parking_lot::Mutex;
use serde_json::json;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::linker;

/// Max dark targets recorded per check (the brightest), to keep noise bounded.
const MAX_DARK_PER_CHECK: usize = 20;
/// AIS interpolation must have fixes within this gap to be trusted.
const AIS_MAX_GAP_S: i64 = 600;

/// Daily processing-request budget (resets at UTC midnight).
pub struct Budget {
    limit: u32,
    used: AtomicU32,
    day: Mutex<NaiveDate>,
}

impl Budget {
    pub fn new(limit: u32) -> Self {
        Self { limit, used: AtomicU32::new(0), day: Mutex::new(Utc::now().date_naive()) }
    }
    fn take(&self) -> bool {
        let today = Utc::now().date_naive();
        {
            let mut d = self.day.lock();
            if *d != today {
                *d = today;
                self.used.store(0, Ordering::Relaxed);
            }
        }
        self.used.fetch_add(1, Ordering::Relaxed) < self.limit
    }
}

#[derive(Clone)]
pub struct Radar {
    pub provider: RadarProvider,
    pub budget: Arc<Budget>,
}

pub async fn run(state: AppState, radar: Radar, mut rx: mpsc::Receiver<RadarJob>) {
    while let Some(job) = rx.recv().await {
        if !radar.provider.enabled() {
            continue;
        }
        let r = match job.clone() {
            RadarJob::Event(id) => for_event(&state, &radar, id).await,
            RadarJob::Tripwire(id) => for_alert(&state, &radar, id).await,
        };
        if let Err(e) = r {
            tracing::warn!(error = %e, ?job, "radar job failed");
        }
    }
}

async fn for_event(state: &AppState, radar: &Radar, id: Uuid) -> anyhow::Result<()> {
    let Some(ev) = state.store.get_event(id).await? else { return Ok(()) };
    if ev.radar_check_id.is_some() {
        return Ok(());
    }
    let rules = state.rules();
    let from = ev.started_at - Duration::hours(rules.radar_window_h);
    let to = (ev.started_at + Duration::hours(rules.radar_window_h)).min(Utc::now());
    let reason = format!("{} event {}", ev.kind, ev.id);
    if let Some(out) = check_around(state, radar, (ev.lat, ev.lon), ev.mmsi, from, to, ev.started_at, &reason).await? {
        tracing::info!(event = %ev.id, check = %out.check.id, finding = ?out.finding, "event radar check");
        state.store.set_event_radar(ev.id, out.check.id).await?;
    }
    Ok(())
}

async fn for_alert(state: &AppState, radar: &Radar, id: Uuid) -> anyhow::Result<()> {
    let Some(alert) = state.store.alert(id).await? else { return Ok(()) };
    let (Some(lat), Some(lon)) = (alert.lat, alert.lon) else { return Ok(()) };
    let rules = state.rules();
    let from = alert.event_ts - Duration::hours(rules.link_window_h);
    let to = (alert.event_ts + Duration::hours(rules.link_window_h)).min(Utc::now());
    check_around(state, radar, (lat, lon), None, from, to, alert.event_ts, &format!("tripwire alert {id}")).await?;
    Ok(())
}

pub struct CheckOutcome {
    pub check: RadarCheck,
    pub finding: RadarFinding,
}

/// Find the pass nearest to `prefer` in [from, to] and check it.
#[allow(clippy::too_many_arguments)]
pub async fn check_around(
    state: &AppState,
    radar: &Radar,
    center: (f64, f64),
    mmsi: Option<Mmsi>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    prefer: DateTime<Utc>,
    reason: &str,
) -> anyhow::Result<Option<CheckOutcome>> {
    if let Some(id) = state.store.reusable_radar_check(center.0, center.1, from, to).await? {
        if let Some(check) = state.store.radar_check(id).await? {
            let finding = match mmsi {
                Some(m) => finding_for(state, &check, m).await?,
                None => RadarFinding::NoData,
            };
            return Ok(Some(CheckOutcome { check, finding }));
        }
    }
    let rules = state.rules();
    let search = BBox::around(center.0, center.1, rules.radar_half_km);
    let passes = radar.provider.passes(&search, from, to).await?;
    let Some(pass) = passes.into_iter().min_by_key(|p| (p.at - prefer).num_seconds().abs()) else {
        let id = state.store.create_radar_check(&search, from, to, radar.provider.source(), reason).await?;
        state.store.finish_radar_check(id, RadarCheckStatus::NoPass, None, None, None, &[]).await?;
        state.publish(WsEvent::RadarCheckDone { id, status: RadarCheckStatus::NoPass, detections: 0 });
        return Ok(state.store.radar_check(id).await?.map(|check| CheckOutcome { check, finding: RadarFinding::NoData }));
    };
    check_at_pass(state, radar, &pass, center, mmsi, from, to, reason).await.map(Some)
}

/// Check one pass. The box is centred where the ship *claims* to be at that
/// moment (if known), so a spoofer's empty reported position becomes evidence.
#[allow(clippy::too_many_arguments)]
pub async fn check_at_pass(
    state: &AppState,
    radar: &Radar,
    pass: &Pass,
    fallback_center: (f64, f64),
    mmsi: Option<Mmsi>,
    window_from: DateTime<Utc>,
    window_to: DateTime<Utc>,
    reason: &str,
) -> anyhow::Result<CheckOutcome> {
    let rules = state.rules();
    let claimed = match mmsi {
        Some(m) => ais_position_at(state, m, pass.at).await?,
        None => None,
    };
    let center = claimed.unwrap_or(fallback_center);

    if let Some(id) = state.store.reusable_radar_check(center.0, center.1, pass.at - Duration::minutes(1), pass.at + Duration::minutes(1)).await? {
        if let Some(check) = state.store.radar_check(id).await? {
            let finding = match mmsi {
                Some(m) => finding_for(state, &check, m).await?,
                None => RadarFinding::NoData,
            };
            return Ok(CheckOutcome { check, finding });
        }
    }

    let bbox = BBox::around(center.0, center.1, rules.radar_half_km);
    let id = state.store.create_radar_check(&bbox, window_from, window_to, radar.provider.source(), reason).await?;
    if !radar.budget.take() {
        state.store.finish_radar_check(id, RadarCheckStatus::Failed, None, Some(&pass.scene_id), Some("daily radar budget reached"), &[]).await?;
        let check = state.store.radar_check(id).await?.expect("just created");
        return Ok(CheckOutcome { check, finding: RadarFinding::NoData });
    }
    Counters::inc(&state.live.counters.radar_requests, 1);
    let blobs = match radar.provider.detect(&bbox, pass, &rules).await {
        Ok(b) => b,
        Err(e) => {
            state.store.finish_radar_check(id, RadarCheckStatus::Failed, None, Some(&pass.scene_id), Some(&e.to_string()), &[]).await?;
            let check = state.store.radar_check(id).await?.expect("just created");
            return Ok(CheckOutcome { check, finding: RadarFinding::NoData });
        }
    };

    // AIS ships in (a slightly larger) box at the pass time.
    let wide = BBox::around(center.0, center.1, rules.radar_half_km + 5.0);
    let fixes = state.store.fixes_in_box(&wide, pass.at - Duration::minutes(30), pass.at + Duration::minutes(30)).await?;
    let mut tracks: BTreeMap<Mmsi, Vec<(DateTime<Utc>, f64, f64)>> = BTreeMap::new();
    for f in fixes {
        tracks.entry(f.mmsi).or_default().push((f.ts, f.lat, f.lon));
    }
    let ais: Vec<(Mmsi, f64, f64)> = tracks.iter().filter_map(|(m, t)| interpolate(t, pass.at, AIS_MAX_GAP_S).map(|(la, lo)| (*m, la, lo))).collect();
    let dets: Vec<(f64, f64)> = blobs.iter().map(|b| (b.lat, b.lon)).collect();
    let matches = match_detections(&dets, &ais, rules.radar_match_m);
    let rows: Vec<_> =
        blobs.iter().zip(&matches).map(|(b, m)| (b.lat, b.lon, b.peak_db as f32, b.pixels as i32, m.mmsi, m.distance_m.map(|d| d as f32))).collect();
    state.store.finish_radar_check(id, RadarCheckStatus::Done, Some(pass.at), Some(&pass.scene_id), None, &rows).await?;
    let check = state.store.radar_check(id).await?.expect("just created");
    tracing::info!(check = %id, detections = rows.len(), ais = ais.len(), at = %pass.at, "radar check done");
    state.publish(WsEvent::RadarCheckDone { id, status: RadarCheckStatus::Done, detections: rows.len() });

    // Dark targets: radar sees a vessel, nobody broadcasts there.
    let mut dark: Vec<_> = check.detections.iter().filter(|d| d.matched_mmsi.is_none()).collect();
    dark.sort_by(|a, b| b.peak_db.total_cmp(&a.peak_db));
    for d in dark.into_iter().take(MAX_DARK_PER_CHECK) {
        let details = json!({ "peak_db": d.peak_db, "pixels": d.pixels, "check_id": id, "detection_id": d.id });
        let ev = VesselEvent {
            id: Uuid::new_v4(),
            mmsi: None,
            kind: EventKind::RadarDark,
            class: EventClass::Inconclusive,
            started_at: pass.at,
            ended_at: None,
            lat: d.lat,
            lon: d.lon,
            reason: format!(
                "{} Many dark targets are legal (small craft, fishing, vessels not required to carry AIS); \
                 it becomes suspicious when linked with other evidence.",
                describe(EventKind::RadarDark, &details)
            ),
            details,
            neighbours: None,
            radar_check_id: Some(id),
        };
        state.store.insert_event(&ev).await?;
        state.publish(WsEvent::EventClassified(ev.clone()));
        linker::on_dark_target(state, &ev).await?;
    }

    let finding = match mmsi {
        Some(m) => finding_for(state, &check, m).await?,
        None => RadarFinding::NoData,
    };
    Ok(CheckOutcome { check, finding })
}

/// Did the radar see ship `mmsi` where its AIS said it was?
/// Records a `radar_mismatch` event the first time a check contradicts the ship.
pub async fn finding_for(state: &AppState, check: &RadarCheck, mmsi: Mmsi) -> anyhow::Result<RadarFinding> {
    let (RadarCheckStatus::Done, Some(at)) = (check.status, check.acquired_at) else { return Ok(RadarFinding::NoData) };
    let Some((lat, lon)) = ais_position_at(state, mmsi, at).await? else { return Ok(RadarFinding::NoData) };
    if !check.bbox.contains(lat, lon) {
        return Ok(RadarFinding::NoData);
    }
    let rules = state.rules();
    let nearest = check.detections.iter().map(|d| geo::haversine_m(lat, lon, d.lat, d.lon)).fold(f64::INFINITY, f64::min);
    if check.detections.iter().any(|d| d.matched_mmsi == Some(mmsi)) || nearest <= rules.radar_match_m {
        return Ok(RadarFinding::Confirmed);
    }
    // Mismatch: write it down once per (ship, check).
    let existing = state
        .store
        .query_events(&store::events::EventFilter {
            mmsi: Some(mmsi),
            kind: Some(EventKind::RadarMismatch),
            from: Some(at),
            to: Some(at),
            limit: 50,
            ..Default::default()
        })
        .await?;
    if !existing.iter().any(|e| e.radar_check_id == Some(check.id)) {
        let nearest_km = if nearest.is_finite() { (nearest / 100.0).round() / 10.0 } else { -1.0 };
        let details = json!({ "nearest_km": nearest_km, "check_id": check.id, "claimed": [lon, lat] });
        let mut reason = describe(EventKind::RadarMismatch, &details);
        if !nearest.is_finite() {
            reason = "Sentinel-1 radar shows no vessel at all near the ship's reported position.".into();
        }
        let ev = VesselEvent {
            id: Uuid::new_v4(),
            mmsi: Some(mmsi),
            kind: EventKind::RadarMismatch,
            class: EventClass::Suspicious,
            started_at: at,
            ended_at: None,
            lat,
            lon,
            details,
            neighbours: None,
            radar_check_id: Some(check.id),
            reason,
        };
        state.store.insert_event(&ev).await?;
        state.live.raise_status(mmsi, Verdict::Suspicious, at);
        state.publish(WsEvent::EventClassified(ev));
    }
    Ok(RadarFinding::Mismatch)
}

/// Where the ship's AIS put it at `t` (needs fixes within 10 min).
pub async fn ais_position_at(state: &AppState, mmsi: Mmsi, t: DateTime<Utc>) -> anyhow::Result<Option<(f64, f64)>> {
    let pts = state.store.track(mmsi, t - Duration::minutes(10), t + Duration::minutes(10), 1000).await?;
    let track: Vec<_> = pts.iter().map(|p| (p.ts, p.lat, p.lon)).collect();
    Ok(interpolate(&track, t, AIS_MAX_GAP_S))
}
