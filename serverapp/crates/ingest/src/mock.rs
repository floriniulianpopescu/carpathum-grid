//! A small simulated Black Sea used when credentials are missing (or for demos).
//!
//! The world knows every ship's *true* position. Mock AIS reports what the
//! ships broadcast (sometimes jammed, sometimes spoofed, sometimes silent) and
//! mock radar reports the truth, so every verdict type appears end-to-end:
//!
//! * a cluster near the Danube approaches that is jammed together every 30 min
//!   (positions teleport to Gelendzhik airport): **victims**;
//! * `OCEAN VOYAGER` spoofs its position 55 km away for 3 h of every 6 h while its
//!   neighbours stay normal: **liar** (radar sees it at its true position);
//! * `SEA FALCON` stops broadcasting for 80 min of every 3 h: **dark**;
//! * an unnamed vessel without AIS loiters off Sulina, near the mock tripwire:
//!   only radar sees it, and tripwire alerts link to it.

use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::Duration,
};

use chrono::{DateTime, Duration as ChronoDuration, Timelike, Utc};
use domain::{geo, AisPosition, BBox, PositionSource, VesselStatic};
use engine::radar::Blob;
use parking_lot::RwLock;
use rand::{rngs::StdRng, Rng, SeedableRng};

use crate::{radar::Pass, IngestMsg, Tx};

pub const JAM_CENTER: (f64, f64) = (44.45, 30.6);
pub const JAM_RADIUS_KM: f64 = 40.0;
/// Where jammed ships "appear": Gelendzhik airport.
pub const SPOOF_TO: (f64, f64) = (44.58, 38.01);
/// Mock tripwire location on the Sulina branch of the Danube.
pub const TRIPWIRE: (f64, f64) = (45.155, 29.66);

pub const LIAR_MMSI: i64 = 626_000_123;
pub const DARKENER_MMSI: i64 = 620_999_777;
/// Internal id for the vessel that never broadcasts AIS.
const NO_AIS_ID: i64 = -1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Behaviour {
    Normal,
    Liar,
    GoesDark,
    NoAis,
}

#[derive(Debug, Clone)]
struct Ship {
    id: i64,
    name: String,
    ship_type: i16,
    lat: f64,
    lon: f64,
    heading: f64,
    speed_kn: f64,
    home: (f64, f64),
    roam_km: f64,
    behaviour: Behaviour,
}

pub struct MockWorld {
    ships: Vec<Ship>,
    truth: HashMap<i64, VecDeque<(DateTime<Utc>, f64, f64)>>,
    rng: StdRng,
}

impl MockWorld {
    pub fn new(seed: u64) -> Self {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut ships = Vec::new();
        let mut next_mmsi = 273_100_000i64;
        let mut cluster = |rng: &mut StdRng, ships: &mut Vec<Ship>, home: (f64, f64), n: usize, roam: f64, names: &[&str]| {
            for i in 0..n {
                next_mmsi += 1 + rng.gen_range(0..900);
                let (lat, lon) = geo::destination(home.0, home.1, rng.gen_range(0.0..360.0), rng.gen_range(0.0..roam * 700.0));
                ships.push(Ship {
                    id: next_mmsi,
                    name: names.get(i % names.len().max(1)).map(|s| format!("{s} {}", i + 1)).unwrap_or_default(),
                    ship_type: [70, 80, 71, 89, 30][i % 5],
                    lat,
                    lon,
                    heading: rng.gen_range(0.0..360.0),
                    speed_kn: rng.gen_range(6.0..13.0),
                    home,
                    roam_km: roam,
                    behaviour: Behaviour::Normal,
                });
            }
        };
        // Jammed together (victims)
        cluster(&mut rng, &mut ships, JAM_CENTER, 8, 18.0, &["DANUBE TRADER", "MARE NIGRUM", "SULINA STAR", "TOMIS"]);
        // Liar's neighbours
        cluster(&mut rng, &mut ships, (43.9, 29.95), 6, 18.0, &["EUXINUS", "MANGALIA", "CALLATIS"]);
        // Darkener's neighbours
        cluster(&mut rng, &mut ships, (43.35, 30.45), 5, 18.0, &["VARNA BAY", "KALIAKRA"]);
        // Constanța approaches
        cluster(&mut rng, &mut ships, (44.1, 29.05), 10, 20.0, &["CONSTANTA PILOT", "AGIGEA", "MIDIA"]);
        // Bosphorus northern approach
        cluster(&mut rng, &mut ships, (41.6, 29.3), 6, 14.0, &["BOSPHORUS", "KARADENIZ"]);

        ships.push(Ship {
            id: LIAR_MMSI,
            name: "OCEAN VOYAGER".into(),
            ship_type: 80,
            lat: 43.9,
            lon: 29.95,
            heading: 45.0,
            speed_kn: 11.0,
            home: (43.9, 29.95),
            roam_km: 15.0,
            behaviour: Behaviour::Liar,
        });
        ships.push(Ship {
            id: DARKENER_MMSI,
            name: "SEA FALCON".into(),
            ship_type: 80,
            lat: 43.35,
            lon: 30.45,
            heading: 200.0,
            speed_kn: 9.0,
            home: (43.35, 30.45),
            roam_km: 15.0,
            behaviour: Behaviour::GoesDark,
        });
        ships.push(Ship {
            id: NO_AIS_ID,
            name: String::new(),
            ship_type: 0,
            lat: 45.12,
            lon: 29.80,
            heading: 90.0,
            speed_kn: 4.0,
            home: (45.12, 29.80),
            roam_km: 5.0,
            behaviour: Behaviour::NoAis,
        });
        Self { ships, truth: HashMap::new(), rng }
    }

    /// Area the mock covers (for GPSJam mocks etc.).
    pub fn area() -> BBox {
        BBox { min_lon: 28.5, min_lat: 41.0, max_lon: 32.0, max_lat: 45.5 }
    }

    pub fn statics(&self) -> Vec<VesselStatic> {
        self.ships
            .iter()
            .filter(|s| s.behaviour != Behaviour::NoAis)
            .map(|s| VesselStatic {
                mmsi: s.id,
                imo: Some(9_000_000 + (s.id % 999_999)),
                name: Some(s.name.clone()),
                callsign: None,
                ship_type: Some(s.ship_type),
                destination: Some(if s.id == LIAR_MMSI { "FOR ORDERS".into() } else { "CONSTANTA".into() }),
            })
            .collect()
    }

    fn jam_active(t: DateTime<Utc>) -> bool {
        (t.timestamp() / 60) % 30 < 6
    }
    fn liar_spoofing(t: DateTime<Utc>) -> bool {
        (t.timestamp() / 3600) % 6 < 3
    }
    fn darkener_silent(t: DateTime<Utc>) -> bool {
        (t.timestamp() / 60) % 180 < 80
    }

    /// Advance the world by `dt_s` and return the AIS each ship broadcasts at `t`.
    pub fn step(&mut self, t: DateTime<Utc>, dt_s: f64) -> Vec<AisPosition> {
        let mut out = Vec::with_capacity(self.ships.len());
        let jam = Self::jam_active(t);
        for s in &mut self.ships {
            // wander around home
            let from_home = geo::haversine_m(s.lat, s.lon, s.home.0, s.home.1) / 1000.0;
            if from_home > s.roam_km {
                let back = bearing(s.lat, s.lon, s.home.0, s.home.1);
                s.heading = back + self.rng.gen_range(-25.0..25.0);
            } else {
                s.heading += self.rng.gen_range(-2.0..2.0);
            }
            s.heading = s.heading.rem_euclid(360.0);
            let (lat, lon) = geo::destination(s.lat, s.lon, s.heading, s.speed_kn * 0.514_444 * dt_s);
            s.lat = lat;
            s.lon = lon;

            let hist = self.truth.entry(s.id).or_default();
            if hist.back().is_none_or(|(ts, _, _)| (t - *ts).num_seconds() >= 60) {
                hist.push_back((t, s.lat, s.lon));
                while hist.front().is_some_and(|(ts, _, _)| (t - *ts).num_hours() > 96) {
                    hist.pop_front();
                }
            }

            let (rlat, rlon) = match s.behaviour {
                Behaviour::NoAis => continue,
                Behaviour::GoesDark if Self::darkener_silent(t) => continue,
                Behaviour::Liar if Self::liar_spoofing(t) => geo::destination(s.lat, s.lon, 225.0, 55_000.0),
                _ if jam && geo::haversine_m(s.lat, s.lon, JAM_CENTER.0, JAM_CENTER.1) / 1000.0 < JAM_RADIUS_KM => {
                    geo::destination(SPOOF_TO.0, SPOOF_TO.1, self.rng.gen_range(0.0..360.0), self.rng.gen_range(0.0..300.0))
                }
                _ => geo::destination(s.lat, s.lon, self.rng.gen_range(0.0..360.0), self.rng.gen_range(0.0..8.0)),
            };
            out.push(AisPosition {
                mmsi: s.id,
                ts: t,
                lat: rlat,
                lon: rlon,
                sog: Some(s.speed_kn as f32),
                cog: Some(s.heading as f32),
                heading: Some(s.heading.round() as f32),
                nav_status: Some(0),
                source: PositionSource::Mock,
            });
        }
        out
    }

    /// True positions of all ships (incl. those without AIS) near time `t`.
    pub fn truth_at(&self, t: DateTime<Utc>) -> Vec<(f64, f64)> {
        self.truth
            .values()
            .filter_map(|h| {
                h.iter()
                    .min_by_key(|(ts, _, _)| (*ts - t).num_seconds().abs())
                    .filter(|(ts, _, _)| (*ts - t).num_seconds().abs() <= 300)
                    .map(|(_, a, b)| (*a, *b))
            })
            .collect()
    }
}

fn bearing(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dl = (lon2 - lon1).to_radians();
    let y = dl.sin() * p2.cos();
    let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

pub type SharedWorld = Arc<RwLock<MockWorld>>;

/// Run the mock AIS stream: first simulate `backfill` of history as fast as the
/// pipeline accepts it, then continue in real time.
pub async fn run_ais(world: SharedWorld, backfill: ChronoDuration, tx: Tx) {
    const STEP_S: i64 = 10;
    let statics = world.read().statics();
    let now = Utc::now();
    for s in statics {
        if tx.send(IngestMsg::Static(s)).await.is_err() {
            return;
        }
    }
    let mut t = now - backfill;
    let mut sent = 0u64;
    while t < Utc::now() {
        let batch = world.write().step(t, STEP_S as f64);
        for p in batch {
            if tx.send(IngestMsg::Position(p)).await.is_err() {
                return;
            }
            sent += 1;
        }
        t += ChronoDuration::seconds(STEP_S);
    }
    tracing::info!(sent, hours = backfill.num_hours(), "mock AIS backfill done, switching to real time");
    let mut tick = tokio::time::interval(Duration::from_secs(STEP_S as u64));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let batch = world.write().step(Utc::now(), STEP_S as f64);
        for p in batch {
            if tx.send(IngestMsg::Position(p)).await.is_err() {
                return;
            }
        }
    }
}

/// Mock Sentinel-1: a "pass" every `interval_h` hours at :21, seeing the truth.
pub struct MockRadar {
    world: SharedWorld,
    interval_h: i64,
}

impl MockRadar {
    pub fn new(world: SharedWorld, interval_h: i64) -> Self {
        Self { world, interval_h: interval_h.max(1) }
    }

    pub fn passes(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<Pass> {
        let to = to.min(Utc::now());
        let mut out = Vec::new();
        let mut t = from.with_minute(21).and_then(|t| t.with_second(0)).and_then(|t| t.with_nanosecond(0)).unwrap_or(from);
        t -= ChronoDuration::hours(t.timestamp() / 3600 % self.interval_h);
        while t <= to {
            if t >= from {
                out.push(Pass { at: t, scene_id: format!("MOCK_S1_IW_GRDH_{}", t.format("%Y%m%dT%H%M%S")) });
            }
            t += ChronoDuration::hours(self.interval_h);
        }
        out
    }

    pub fn detect(&self, bbox: &BBox, pass: &Pass) -> Vec<Blob> {
        let mut rng = StdRng::seed_from_u64(pass.at.timestamp() as u64);
        self.world
            .read()
            .truth_at(pass.at)
            .into_iter()
            .filter(|(lat, lon)| bbox.contains(*lat, *lon))
            .map(|(lat, lon)| {
                let (lat, lon) = geo::destination(lat, lon, rng.gen_range(0.0..360.0), rng.gen_range(0.0..60.0));
                Blob { lat, lon, peak_db: rng.gen_range(-3.0..6.0), pixels: rng.gen_range(3..14) }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_produces_all_behaviours() {
        let mut w = MockWorld::new(7);
        // A time when jamming, spoofing and silence are all active:
        // minute 0 of an hour divisible by 6 -> jam (min%30<6), liar (h%6<3), dark (min%180<80).
        let t = DateTime::from_timestamp(6 * 3600 * 1000, 0).unwrap();
        let ais = w.step(t, 10.0);
        assert!(ais.iter().all(|p| p.mmsi != DARKENER_MMSI && p.mmsi != NO_AIS_ID));
        let jammed = ais.iter().filter(|p| geo::haversine_m(p.lat, p.lon, SPOOF_TO.0, SPOOF_TO.1) < 1000.0).count();
        assert!(jammed >= 5, "{jammed}");
        assert_eq!(w.truth_at(t).len(), w.ships.len());
    }

    #[test]
    fn mock_passes_are_spaced() {
        let r = MockRadar::new(Arc::new(RwLock::new(MockWorld::new(1))), 3);
        let to = Utc::now();
        let p = r.passes(to - ChronoDuration::hours(12), to);
        assert!((3..=5).contains(&p.len()), "{}", p.len());
    }
}
