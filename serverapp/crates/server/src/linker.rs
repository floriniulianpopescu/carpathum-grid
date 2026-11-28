//! Link Kinéis tripwire alerts and dark radar targets that are close in time
//! and place into one case, raising its risk as evidence accumulates.

use api::AppState;
use chrono::Duration;
use domain::{geo, BBox, EventKind, RiskLevel, TripwireAlert, VesselEvent, WsEvent};
use store::events::EventFilter;

pub async fn on_alert(state: &AppState, alert: &TripwireAlert) -> anyhow::Result<()> {
    let (Some(lat), Some(lon)) = (alert.lat, alert.lon) else { return Ok(()) };
    let rules = state.rules();
    let w = Duration::hours(rules.link_window_h);
    let darks: Vec<VesselEvent> = state
        .store
        .query_events(&EventFilter {
            kind: Some(EventKind::RadarDark),
            bbox: Some(BBox::around(lat, lon, rules.link_radius_km)),
            from: Some(alert.event_ts - w),
            to: Some(alert.event_ts + w),
            limit: 50,
            ..Default::default()
        })
        .await?
        .into_iter()
        .filter(|e| geo::haversine_m(lat, lon, e.lat, e.lon) <= rules.link_radius_km * 1000.0)
        .collect();
    let summary = alert_summary(alert, darks.first(), lat, lon);
    let risk = if darks.is_empty() { RiskLevel::Medium } else { RiskLevel::High };
    let event_ids: Vec<_> = darks.iter().map(|e| e.id).collect();
    upsert_case(state, lat, lon, risk, &summary, &event_ids, &[alert.id]).await
}

pub async fn on_dark_target(state: &AppState, ev: &VesselEvent) -> anyhow::Result<()> {
    let rules = state.rules();
    let w = Duration::hours(rules.link_window_h);
    let alerts = state.store.engine_alerts_near(ev.lat, ev.lon, rules.link_radius_km * 1000.0, ev.started_at - w, ev.started_at + w).await?;
    let Some(first) = alerts.first() else { return Ok(()) };
    let risk = if alerts.len() >= 2 { RiskLevel::Critical } else { RiskLevel::High };
    let (lat, lon) = (first.lat.unwrap_or(ev.lat), first.lon.unwrap_or(ev.lon));
    let summary = alert_summary(first, Some(ev), lat, lon);
    let alert_ids: Vec<_> = alerts.iter().map(|a| a.id).collect();
    upsert_case(state, lat, lon, risk, &summary, &[ev.id], &alert_ids).await
}

async fn upsert_case(
    state: &AppState,
    lat: f64,
    lon: f64,
    risk: RiskLevel,
    summary: &str,
    event_ids: &[uuid::Uuid],
    alert_ids: &[uuid::Uuid],
) -> anyhow::Result<()> {
    let rules = state.rules();
    let since = chrono::Utc::now() - Duration::hours(rules.link_window_h * 2);
    let case = match state.store.open_case_near(lat, lon, rules.link_radius_km * 1000.0, since).await? {
        Some(c) => state.store.extend_case(c.id, risk, Some(summary), event_ids, alert_ids).await?,
        None => Some(state.store.create_case(lat, lon, risk, summary, event_ids, alert_ids).await?),
    };
    if let Some(c) = case {
        tracing::info!(case = %c.id, risk = %c.risk_level, "case updated");
        state.publish(WsEvent::CaseUpdated(c));
    }
    Ok(())
}

fn alert_summary(a: &TripwireAlert, dark: Option<&VesselEvent>, lat: f64, lon: f64) -> String {
    let mut s =
        format!("Engine noise at tripwire node {} (peak {}, {} s) at {} UTC.", a.node_id, a.peak_sound, a.duration_s, a.event_ts.format("%Y-%m-%d %H:%M"));
    if let Some(d) = dark {
        let km = geo::haversine_m(lat, lon, d.lat, d.lon) / 1000.0;
        let h = (d.started_at - a.event_ts).num_minutes() as f64 / 60.0;
        s.push_str(&format!(" Sentinel-1 saw a vessel without AIS {km:.1} km away, {:.1} h {}.", h.abs(), if h >= 0.0 { "later" } else { "earlier" }));
    } else {
        s.push_str(" No radar confirmation yet.");
    }
    s
}
