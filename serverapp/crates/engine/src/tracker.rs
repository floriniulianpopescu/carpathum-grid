//! Incremental per-ship anomaly detection on the live AIS stream.
//!
//! O(1) work per message, a few dozen bytes of state per ship.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use domain::{geo, AisPosition, BBox, EventKind, Mmsi};
use serde_json::json;

use crate::Rules;

/// A freshly detected anomaly, before neighbour classification.
#[derive(Debug, Clone, PartialEq)]
pub struct Anomaly {
    pub mmsi: Mmsi,
    pub kind: EventKind,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    /// Where the ship most plausibly *was* (pre-jump / last good fix).
    pub lat: f64,
    pub lon: f64,
    pub details: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TrackerOutput {
    New(Anomaly),
    /// A gap raised by [`Tracker::sweep`] has ended: the ship is back.
    GapClosed {
        mmsi: Mmsi,
        started_at: DateTime<Utc>,
        ended_at: DateTime<Utc>,
        lat: f64,
        lon: f64,
        moved_m: f64,
    },
}

#[derive(Debug, Clone)]
struct ShipState {
    ts: DateTime<Utc>,
    lat: f64,
    lon: f64,
    freeze_start: Option<(DateTime<Utc>, f64, f64)>,
    freeze_emitted: bool,
    last_jump: Option<DateTime<Utc>>,
    open_gap: Option<DateTime<Utc>>,
}

pub struct Tracker {
    ships: HashMap<Mmsi, ShipState>,
    area: BBox,
}

impl Tracker {
    pub fn new(area: BBox) -> Self {
        Self { ships: HashMap::with_capacity(8192), area }
    }

    pub fn len(&self) -> usize {
        self.ships.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ships.is_empty()
    }

    /// Feed one position; returns anomalies it reveals.
    pub fn observe(&mut self, p: &AisPosition, rules: &Rules, out: &mut Vec<TrackerOutput>) {
        let Some(s) = self.ships.get_mut(&p.mmsi) else {
            self.ships
                .insert(p.mmsi, ShipState { ts: p.ts, lat: p.lat, lon: p.lon, freeze_start: None, freeze_emitted: false, last_jump: None, open_gap: None });
            return;
        };
        // Out-of-order or duplicate message: ignore.
        if p.ts <= s.ts {
            return;
        }
        let dt_s = (p.ts - s.ts).num_milliseconds() as f64 / 1000.0;
        let dist = geo::haversine_m(s.lat, s.lon, p.lat, p.lon);

        // --- gap ---
        if let Some(gap_start) = s.open_gap.take() {
            out.push(TrackerOutput::GapClosed { mmsi: p.mmsi, started_at: gap_start, ended_at: p.ts, lat: p.lat, lon: p.lon, moved_m: dist });
        } else if dt_s >= (rules.gap_minutes * 60) as f64 && !near_edge(&self.area, s.lat, s.lon, rules.gap_edge_margin_km) {
            out.push(TrackerOutput::New(Anomaly {
                mmsi: p.mmsi,
                kind: EventKind::Gap,
                started_at: s.ts,
                ended_at: Some(p.ts),
                lat: s.lat,
                lon: s.lon,
                details: json!({ "gap_min": (dt_s / 60.0).round(), "moved_km": round1(dist / 1000.0), "reappeared": [p.lon, p.lat] }),
            }));
        }

        // --- impossible jump ---
        let knots = if dt_s > 0.0 { geo::mps_to_knots(dist / dt_s) } else { f64::INFINITY };
        let is_jump = dist >= rules.min_jump_m && knots > rules.max_speed_kn;
        if is_jump {
            // Cooldown counts from the last *emitted* jump, so the jump back from a
            // spoofed position is folded in, but the next jamming episode is not.
            let cooled = s.last_jump.is_none_or(|t| p.ts - t >= Duration::minutes(rules.jump_cooldown_min));
            if cooled {
                s.last_jump = Some(p.ts);
                out.push(TrackerOutput::New(Anomaly {
                    mmsi: p.mmsi,
                    kind: EventKind::Jump,
                    started_at: s.ts,
                    ended_at: Some(p.ts),
                    lat: s.lat,
                    lon: s.lon,
                    details: json!({
                        "jump_km": round1(dist / 1000.0),
                        "implied_kn": knots.min(99_999.0).round(),
                        "to": [p.lon, p.lat],
                    }),
                }));
            }
            s.freeze_start = None;
            s.freeze_emitted = false;
        }

        // --- frozen position while "moving" ---
        let moving = p.sog.is_some_and(|v| v as f64 >= rules.freeze_min_sog);
        match s.freeze_start {
            Some((t0, flat, flon)) if moving && geo::haversine_m(flat, flon, p.lat, p.lon) <= rules.freeze_max_move_m => {
                if !s.freeze_emitted && p.ts - t0 >= Duration::minutes(rules.freeze_min_minutes) {
                    out.push(TrackerOutput::New(Anomaly {
                        mmsi: p.mmsi,
                        kind: EventKind::Freeze,
                        started_at: t0,
                        ended_at: Some(p.ts),
                        lat: flat,
                        lon: flon,
                        details: json!({ "frozen_min": (p.ts - t0).num_minutes(), "reported_sog": p.sog }),
                    }));
                    s.freeze_emitted = true;
                }
            }
            _ if moving && !is_jump => {
                s.freeze_start = Some((p.ts, p.lat, p.lon));
                s.freeze_emitted = false;
            }
            _ => {
                s.freeze_start = None;
                s.freeze_emitted = false;
            }
        }

        s.ts = p.ts;
        s.lat = p.lat;
        s.lon = p.lon;
    }

    /// Raise open gaps for ships that went silent. Call periodically in live mode.
    pub fn sweep(&mut self, now: DateTime<Utc>, rules: &Rules, out: &mut Vec<TrackerOutput>) {
        let gap = Duration::minutes(rules.gap_minutes);
        let evict = Duration::hours(24);
        let area = self.area;
        self.ships.retain(|mmsi, s| {
            let silent = now - s.ts;
            if silent > evict {
                return false;
            }
            if s.open_gap.is_none() && silent >= gap && !near_edge(&area, s.lat, s.lon, rules.gap_edge_margin_km) {
                s.open_gap = Some(s.ts);
                out.push(TrackerOutput::New(Anomaly {
                    mmsi: *mmsi,
                    kind: EventKind::Gap,
                    started_at: s.ts,
                    ended_at: None,
                    lat: s.lat,
                    lon: s.lon,
                    details: json!({ "open": true }),
                }));
            }
            true
        });
    }
}

fn near_edge(area: &BBox, lat: f64, lon: f64, margin_km: f64) -> bool {
    let dlat = margin_km / 111.32;
    let dlon = margin_km / (111.32 * lat.to_radians().cos().max(0.01));
    lat - area.min_lat < dlat || area.max_lat - lat < dlat || lon - area.min_lon < dlon || area.max_lon - lon < dlon
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::PositionSource;

    const AREA: BBox = BBox { min_lon: 27.0, min_lat: 40.5, max_lon: 42.0, max_lat: 47.5 };

    fn pos(mmsi: Mmsi, min: i64, lat: f64, lon: f64, sog: f32) -> AisPosition {
        AisPosition {
            mmsi,
            ts: DateTime::from_timestamp(1_800_000_000 + min * 60, 0).unwrap(),
            lat,
            lon,
            sog: Some(sog),
            cog: None,
            heading: None,
            nav_status: None,
            source: PositionSource::Mock,
        }
    }

    fn news(out: &[TrackerOutput]) -> Vec<EventKind> {
        out.iter().filter_map(|o| if let TrackerOutput::New(a) = o { Some(a.kind) } else { None }).collect()
    }

    #[test]
    fn detects_impossible_jump() {
        let r = Rules::default();
        let mut t = Tracker::new(AREA);
        let mut out = vec![];
        t.observe(&pos(1, 0, 43.5, 31.0, 12.0), &r, &mut out);
        t.observe(&pos(1, 1, 43.501, 31.003, 12.0), &r, &mut out);
        assert!(out.is_empty());
        // 1 minute later, ~200 km away
        t.observe(&pos(1, 2, 45.3, 31.0, 12.0), &r, &mut out);
        assert_eq!(news(&out), vec![EventKind::Jump]);
    }

    #[test]
    fn jump_cooldown_suppresses_return_jump() {
        let r = Rules::default();
        let mut t = Tracker::new(AREA);
        let mut out = vec![];
        t.observe(&pos(1, 0, 43.5, 31.0, 12.0), &r, &mut out);
        t.observe(&pos(1, 1, 45.3, 31.0, 12.0), &r, &mut out);
        t.observe(&pos(1, 2, 43.5, 31.0, 12.0), &r, &mut out);
        assert_eq!(news(&out), vec![EventKind::Jump]);
    }

    #[test]
    fn repeated_jamming_episodes_each_raise_a_jump() {
        let r = Rules::default();
        let mut t = Tracker::new(AREA);
        let mut out = vec![];
        // every 30 min: 6 min teleported to a far point, then back
        for m in 0..180 {
            let jammed = m % 30 < 6;
            let (lat, lon) = if jammed { (44.58, 38.01) } else { (43.5, 31.0 + m as f64 * 0.002) };
            t.observe(&pos(1, m, lat, lon, 8.0), &r, &mut out);
        }
        assert_eq!(news(&out).len(), 6, "{:?}", news(&out));
    }

    #[test]
    fn detects_freeze_while_moving() {
        let r = Rules::default();
        let mut t = Tracker::new(AREA);
        let mut out = vec![];
        for m in 0..=12 {
            t.observe(&pos(1, m, 43.5, 31.0, 11.0), &r, &mut out);
        }
        assert_eq!(news(&out), vec![EventKind::Freeze]);
    }

    #[test]
    fn anchored_ship_is_not_frozen() {
        let r = Rules::default();
        let mut t = Tracker::new(AREA);
        let mut out = vec![];
        for m in 0..=30 {
            t.observe(&pos(1, m, 43.5, 31.0, 0.1), &r, &mut out);
        }
        assert!(out.is_empty());
    }

    #[test]
    fn gap_in_stream_and_sweep() {
        let r = Rules::default();
        let mut t = Tracker::new(AREA);
        let mut out = vec![];
        t.observe(&pos(1, 0, 43.5, 31.0, 10.0), &r, &mut out);
        t.observe(&pos(1, 90, 43.6, 31.2, 10.0), &r, &mut out);
        assert_eq!(news(&out), vec![EventKind::Gap]);

        out.clear();
        t.sweep(DateTime::from_timestamp(1_800_000_000 + 200 * 60, 0).unwrap(), &r, &mut out);
        assert_eq!(news(&out), vec![EventKind::Gap]);
        out.clear();
        t.observe(&pos(1, 210, 43.7, 31.3, 10.0), &r, &mut out);
        assert!(matches!(out[0], TrackerOutput::GapClosed { .. }));
    }

    #[test]
    fn no_gap_near_area_edge() {
        let r = Rules::default();
        let mut t = Tracker::new(AREA);
        let mut out = vec![];
        t.observe(&pos(1, 0, 43.5, 27.05, 10.0), &r, &mut out);
        t.observe(&pos(1, 120, 43.5, 27.06, 10.0), &r, &mut out);
        assert!(out.is_empty());
    }
}
