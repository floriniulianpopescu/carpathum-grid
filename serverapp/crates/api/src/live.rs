//! In-memory live picture: latest position + current status per ship.
//! Serves the live map without touching the database.

use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicU64, Ordering},
};

use chrono::{DateTime, Duration, Utc};
use domain::{AisPosition, BBox, LivePosition, Mmsi, Verdict};
use parking_lot::{Mutex, RwLock};

#[derive(Default)]
pub struct Counters {
    pub messages: AtomicU64,
    pub positions_stored: AtomicU64,
    pub events: AtomicU64,
    pub tripwire_messages: AtomicU64,
    pub radar_requests: AtomicU64,
}

impl Counters {
    pub fn inc(c: &AtomicU64, n: u64) {
        c.fetch_add(n, Ordering::Relaxed);
    }
    pub fn get(c: &AtomicU64) -> u64 {
        c.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
pub struct Live {
    positions: RwLock<HashMap<Mmsi, LivePosition>>,
    names: RwLock<HashMap<Mmsi, String>>,
    status: RwLock<HashMap<Mmsi, (Verdict, DateTime<Utc>)>>,
    dirty: Mutex<HashSet<Mmsi>>,
    pub counters: Counters,
}

/// How long a status sticks to a ship on the live map.
const STATUS_TTL_H: i64 = 24;

impl Live {
    pub fn update(&self, p: &AisPosition) {
        let name = self.names.read().get(&p.mmsi).cloned();
        let status = self.current_status(p.mmsi, p.ts);
        let mut map = self.positions.write();
        if map.get(&p.mmsi).is_some_and(|old| old.ts >= p.ts) {
            return;
        }
        map.insert(p.mmsi, LivePosition { mmsi: p.mmsi, name, ts: p.ts, lat: p.lat, lon: p.lon, sog: p.sog, cog: p.cog, status });
        drop(map);
        self.dirty.lock().insert(p.mmsi);
    }

    pub fn set_name(&self, mmsi: Mmsi, name: String) {
        if let Some(p) = self.positions.write().get_mut(&mmsi) {
            p.name = Some(name.clone());
        }
        self.names.write().insert(mmsi, name);
    }

    /// Raise a ship's status (never lowers it within the TTL).
    pub fn raise_status(&self, mmsi: Mmsi, v: Verdict, at: DateTime<Utc>) {
        let mut st = self.status.write();
        let cur = st.get(&mmsi).copied();
        let keep = cur.is_some_and(|(cv, ct)| cv >= v && at - ct < Duration::hours(STATUS_TTL_H));
        if !keep {
            st.insert(mmsi, (v, at));
            drop(st);
            if let Some(p) = self.positions.write().get_mut(&mmsi) {
                p.status = v;
            }
            self.dirty.lock().insert(mmsi);
        }
    }

    fn current_status(&self, mmsi: Mmsi, now: DateTime<Utc>) -> Verdict {
        match self.status.read().get(&mmsi) {
            Some((v, t)) if now - *t < Duration::hours(STATUS_TTL_H) => *v,
            _ => Verdict::Normal,
        }
    }

    pub fn in_bbox(&self, b: Option<&BBox>, max_age: Duration, limit: usize) -> Vec<LivePosition> {
        let cutoff = Utc::now() - max_age;
        self.positions.read().values().filter(|p| p.ts >= cutoff && b.is_none_or(|b| b.contains(p.lat, p.lon))).take(limit).cloned().collect()
    }

    pub fn get(&self, mmsi: Mmsi) -> Option<LivePosition> {
        self.positions.read().get(&mmsi).cloned()
    }

    /// Positions changed since the last call (for WebSocket pushes).
    pub fn take_dirty(&self) -> Vec<LivePosition> {
        let ids: Vec<Mmsi> = self.dirty.lock().drain().collect();
        let map = self.positions.read();
        ids.iter().filter_map(|m| map.get(m).cloned()).collect()
    }

    pub fn tracked(&self) -> usize {
        self.positions.read().len()
    }

    /// Drop ships not heard from in a day.
    pub fn evict(&self, max_age: Duration) {
        let cutoff = Utc::now() - max_age;
        self.positions.write().retain(|_, p| p.ts >= cutoff);
    }
}
