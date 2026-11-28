//! The hot path: every ingested message goes through here.
//!
//! Per message: update the live cache, run the O(1) anomaly tracker, and
//! queue the position. Every 500 ms the batch is written with one UNNEST insert.

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use api::{live::Counters, AppState, RadarJob};
use chrono::{DateTime, Utc};
use domain::{AisPosition, BBox, EventClass, Mmsi, TripwireEventType, VesselEvent, WsEvent};
use engine::{
    classify::describe,
    tracker::{Tracker, TrackerOutput},
};
use ingest::IngestMsg;
use kineis_codec::{EventType, TripwirePayload};
use serde_json::json;
use store::tripwires::NewAlert;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::linker;

/// The stream clock (Unix ms): the newest timestamp seen. Drives gap sweeps and
/// classification so replays and backfills behave like live data.
pub type Clock = Arc<AtomicI64>;

pub fn clock_now(c: &Clock) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(c.load(Ordering::Relaxed)).unwrap_or_else(Utc::now)
}

pub struct Pipeline {
    state: AppState,
    tracker: Tracker,
    rules: engine::Rules,
    last_stored: HashMap<Mmsi, DateTime<Utc>>,
    batch: Vec<AisPosition>,
    outputs: Vec<TrackerOutput>,
    clock: Clock,
    last_msg: Instant,
    live_mode: bool,
    store_min_interval_s: i64,
}

impl Pipeline {
    pub fn new(state: AppState, area: BBox, clock: Clock, live_mode: bool, store_min_interval_s: i64) -> Self {
        let rules = state.rules();
        Self {
            state,
            tracker: Tracker::new(area),
            rules,
            last_stored: HashMap::with_capacity(8192),
            batch: Vec::with_capacity(4096),
            outputs: Vec::new(),
            clock,
            last_msg: Instant::now(),
            live_mode,
            store_min_interval_s,
        }
    }

    pub async fn run(mut self, mut rx: mpsc::Receiver<IngestMsg>) {
        let mut flush = tokio::time::interval(Duration::from_millis(500));
        let mut sweep = tokio::time::interval(Duration::from_secs(60));
        flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                msg = rx.recv() => match msg {
                    Some(m) => {
                        self.handle(m).await;
                        if self.batch.len() >= 4000 {
                            self.flush().await;
                        }
                    }
                    None => {
                        self.flush().await;
                        tracing::info!("ingest channel closed, pipeline stopping");
                        return;
                    }
                },
                _ = flush.tick() => self.flush().await,
                _ = sweep.tick() => self.sweep(),
            }
        }
    }

    async fn handle(&mut self, m: IngestMsg) {
        self.last_msg = Instant::now();
        match m {
            IngestMsg::Position(p) => {
                Counters::inc(&self.state.live.counters.messages, 1);
                let ms = p.ts.timestamp_millis();
                if ms > self.clock.load(Ordering::Relaxed) && p.ts <= Utc::now() + chrono::Duration::minutes(5) {
                    self.clock.store(ms, Ordering::Relaxed);
                }
                self.state.live.update(&p);
                let before = self.outputs.len();
                self.tracker.observe(&p, &self.rules, &mut self.outputs);
                let anomalous = self.outputs.len() > before;
                let due = self.last_stored.get(&p.mmsi).is_none_or(|t| (p.ts - *t).num_seconds() >= self.store_min_interval_s);
                if due || anomalous {
                    self.last_stored.insert(p.mmsi, p.ts);
                    self.batch.push(p);
                }
            }
            IngestMsg::Static(s) => {
                if let Some(name) = &s.name {
                    self.state.live.set_name(s.mmsi, name.clone());
                }
                if let Err(e) = self.state.store.upsert_static(&s, clock_now(&self.clock)).await {
                    tracing::warn!(error = %e, mmsi = s.mmsi, "static upsert failed");
                }
            }
            IngestMsg::Tripwire { raw, received_at } => {
                Counters::inc(&self.state.live.counters.tripwire_messages, 1);
                let state = self.state.clone();
                tokio::spawn(async move {
                    if let Err(e) = handle_tripwire(&state, raw, received_at).await {
                        tracing::warn!(error = %e, "tripwire message failed");
                    }
                });
            }
        }
    }

    fn sweep(&mut self) {
        let mut now = clock_now(&self.clock);
        // A quiet live stream must still age ships into gaps.
        if self.live_mode && self.last_msg.elapsed() > Duration::from_secs(120) {
            now = Utc::now();
        }
        self.tracker.sweep(now, &self.rules, &mut self.outputs);
        self.last_stored.retain(|_, t| (now - *t).num_hours() < 24);
    }

    async fn flush(&mut self) {
        if !self.batch.is_empty() {
            let batch = std::mem::take(&mut self.batch);
            match self.state.store.insert_positions(&batch).await {
                Ok(n) => Counters::inc(&self.state.live.counters.positions_stored, n),
                Err(e) => tracing::error!(error = %e, n = batch.len(), "position batch insert failed"),
            }
            self.batch = batch;
            self.batch.clear();
        }
        for out in std::mem::take(&mut self.outputs) {
            match out {
                TrackerOutput::New(a) => {
                    let ev = VesselEvent {
                        id: Uuid::new_v4(),
                        mmsi: Some(a.mmsi),
                        kind: a.kind,
                        class: EventClass::Pending,
                        started_at: a.started_at,
                        ended_at: a.ended_at,
                        lat: a.lat,
                        lon: a.lon,
                        reason: describe(a.kind, &a.details),
                        details: a.details,
                        neighbours: None,
                        radar_check_id: None,
                    };
                    match self.state.store.insert_event(&ev).await {
                        Ok(true) => Counters::inc(&self.state.live.counters.events, 1),
                        Ok(false) => {}
                        Err(e) => tracing::error!(error = %e, "event insert failed"),
                    }
                }
                TrackerOutput::GapClosed { mmsi, started_at, ended_at, lat, lon, moved_m } => {
                    let details = json!({
                        "gap_min": (ended_at - started_at).num_minutes(),
                        "moved_km": (moved_m / 100.0).round() / 10.0,
                        "reappeared": [lon, lat],
                    });
                    if let Err(e) = self.state.store.close_open_gap(mmsi, ended_at, details).await {
                        tracing::error!(error = %e, "gap close failed");
                    }
                }
            }
        }
        // Pick up rule changes made through the API.
        self.rules = self.state.rules();
    }
}

async fn handle_tripwire(state: &AppState, raw: Vec<u8>, received_at: DateTime<Utc>) -> anyhow::Result<()> {
    let p = TripwirePayload::decode(&raw)?;
    let event_type = match p.event_type {
        EventType::Engine => TripwireEventType::Engine,
        EventType::ManualReport => TripwireEventType::ManualReport,
        EventType::Tamper => TripwireEventType::Tamper,
        EventType::Heartbeat => TripwireEventType::Heartbeat,
        EventType::Unknown(_) => TripwireEventType::Unknown,
    };
    // The kit has no GNSS/RTC guarantee: distrust timestamps far from reception.
    let claimed = DateTime::from_timestamp(p.timestamp as i64, 0);
    let event_ts = claimed.filter(|t| (received_at - *t).num_hours().abs() < 48).unwrap_or(received_at);
    let alert = state
        .store
        .insert_alert(&NewAlert {
            node_id: p.node_id as i32,
            event_type,
            event_ts,
            peak_sound: p.peak_sound as i32,
            duration_s: p.duration_s as i32,
            light: p.light as i32,
            tamper: p.tamper,
            temperature_c: p.temperature_c,
            battery_pct: p.battery_pct as i16,
            seq: p.seq as i32,
            raw,
        })
        .await?;
    let Some(alert) = alert else {
        tracing::debug!(node = p.node_id, seq = p.seq, "duplicate tripwire message");
        return Ok(());
    };
    tracing::info!(node = alert.node_id, kind = %alert.event_type, seq = alert.seq, "tripwire alert");
    state.publish(WsEvent::TripwireAlert(alert.clone()));
    if matches!(alert.event_type, TripwireEventType::Engine | TripwireEventType::ManualReport) && alert.lat.is_some() {
        linker::on_alert(state, &alert).await?;
        let _ = state.jobs.radar.try_send(RadarJob::Tripwire(alert.id));
    }
    Ok(())
}
