//! Shared domain types for Carpathum Grid.
//!
//! Used by the server and (without the `openapi` feature) by the Tauri apps,
//! so wire formats stay identical everywhere.

pub mod geo;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Maritime Mobile Service Identity (9 digits). Stored as i64 for Postgres.
pub type Mmsi = i64;

macro_rules! schema {
    ($($item:item)*) => {
        $(
            #[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
            $item
        )*
    };
}

schema! {
    /// A geographic point (WGS84).
    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    pub struct GeoPoint {
        pub lat: f64,
        pub lon: f64,
    }

    /// Bounding box: min/max longitude and latitude.
    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    pub struct BBox {
        pub min_lon: f64,
        pub min_lat: f64,
        pub max_lon: f64,
        pub max_lat: f64,
    }

    /// Where an AIS message came from.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum PositionSource {
        Aisstream,
        Replay,
        Mock,
    }

    /// One AIS position report.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct AisPosition {
        pub mmsi: Mmsi,
        pub ts: DateTime<Utc>,
        pub lat: f64,
        pub lon: f64,
        /// Speed over ground, knots.
        pub sog: Option<f32>,
        /// Course over ground, degrees.
        pub cog: Option<f32>,
        pub heading: Option<f32>,
        pub nav_status: Option<i16>,
        pub source: PositionSource,
    }

    /// Static/voyage data broadcast by a vessel.
    #[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
    pub struct VesselStatic {
        pub mmsi: Mmsi,
        pub imo: Option<i64>,
        pub name: Option<String>,
        pub callsign: Option<String>,
        pub ship_type: Option<i16>,
        pub destination: Option<String>,
    }

    /// Vessel identity as known by the platform.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Vessel {
        pub mmsi: Mmsi,
        pub imo: Option<i64>,
        pub name: Option<String>,
        pub callsign: Option<String>,
        pub ship_type: Option<i16>,
        pub destination: Option<String>,
        pub first_seen: DateTime<Utc>,
        pub last_seen: DateTime<Utc>,
    }

    /// One point of a vessel track.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct TrackPoint {
        pub ts: DateTime<Utc>,
        pub lat: f64,
        pub lon: f64,
        pub sog: Option<f32>,
        pub cog: Option<f32>,
    }

    /// Latest known position plus current status, for live maps.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct LivePosition {
        pub mmsi: Mmsi,
        pub name: Option<String>,
        pub ts: DateTime<Utc>,
        pub lat: f64,
        pub lon: f64,
        pub sog: Option<f32>,
        pub cog: Option<f32>,
        pub status: Verdict,
    }

    /// Kinds of anomalies the engine detects.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum EventKind {
        /// No AIS messages for longer than the gap threshold.
        Gap,
        /// Position jumped further than physically possible.
        Jump,
        /// Position frozen while the ship reports it is moving.
        Freeze,
        /// Radar sees a vessel where no AIS ship is reporting.
        RadarDark,
        /// Radar does not see the ship at its reported AIS position.
        RadarMismatch,
    }

    /// Victim vs liar classification of an anomaly.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum EventClass {
        /// Waiting for the neighbour window to close.
        Pending,
        /// Area-wide interference: neighbours affected too (victim).
        Jammed,
        /// Only this ship affected while neighbours were normal (liar).
        Suspicious,
        /// Not enough evidence either way.
        Inconclusive,
    }

    /// What the neighbourhood looked like around an anomaly.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct NeighbourStats {
        /// Distinct other vessels reporting in the radius/time window.
        pub neighbours: i32,
        /// How many of them had an anomaly in the same window.
        pub affected: i32,
        /// affected / neighbours (0 when there are no neighbours).
        pub ratio: f32,
        /// GPSJam share of aircraft with bad navigation that day, if known.
        pub gpsjam_pct_bad: Option<f32>,
        pub radius_km: f32,
        pub window_min: i32,
    }

    /// An anomaly on a vessel (or an unidentified radar target).
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct VesselEvent {
        pub id: Uuid,
        pub mmsi: Option<Mmsi>,
        pub kind: EventKind,
        pub class: EventClass,
        pub started_at: DateTime<Utc>,
        pub ended_at: Option<DateTime<Utc>>,
        pub lat: f64,
        pub lon: f64,
        /// Kind-specific numbers (jump distance, implied speed, gap length...).
        #[cfg_attr(feature = "openapi", schema(value_type = Object))]
        pub details: serde_json::Value,
        pub neighbours: Option<NeighbourStats>,
        pub radar_check_id: Option<Uuid>,
        /// Plain-language explanation.
        pub reason: String,
    }

    /// Overall verdict for a vessel or voyage.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
    #[serde(rename_all = "snake_case")]
    pub enum Verdict {
        Normal,
        Jammed,
        Dark,
        Suspicious,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
    #[serde(rename_all = "snake_case")]
    pub enum RiskLevel {
        Low,
        Medium,
        High,
        Critical,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum RadarCheckStatus {
        Pending,
        Done,
        /// No Sentinel-1 acquisition in the time window.
        NoPass,
        Failed,
    }

    /// One Sentinel-1 look at an area around an event or a voyage.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct RadarCheck {
        pub id: Uuid,
        pub status: RadarCheckStatus,
        pub bbox: BBox,
        pub window_from: DateTime<Utc>,
        pub window_to: DateTime<Utc>,
        pub acquired_at: Option<DateTime<Utc>>,
        pub scene_id: Option<String>,
        pub source: String,
        pub reason: String,
        pub detections: Vec<RadarDetection>,
        pub error: Option<String>,
        pub created_at: DateTime<Utc>,
    }

    /// A bright radar target (likely a vessel).
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct RadarDetection {
        pub id: Uuid,
        pub lat: f64,
        pub lon: f64,
        /// Peak backscatter in dB.
        pub peak_db: f32,
        pub pixels: i32,
        /// AIS vessel matched to this target, if any.
        pub matched_mmsi: Option<Mmsi>,
        pub match_distance_m: Option<f32>,
    }

    /// GPSJam daily interference for one H3 cell (resolution 4).
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct InterferenceCell {
        pub day: NaiveDate,
        /// H3 cell index as a hex string.
        pub h3: String,
        pub good: i32,
        pub bad: i32,
        pub pct_bad: f32,
        /// Cell outline as [lon, lat] pairs, ready to draw.
        pub boundary: Vec<[f64; 2]>,
    }

    /// A Kinéis riverbank tripwire unit.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Tripwire {
        pub id: Uuid,
        /// Node id carried inside the Kinéis payload.
        pub node_id: i32,
        pub name: String,
        pub lat: f64,
        pub lon: f64,
        pub active: bool,
        pub last_alert_at: Option<DateTime<Utc>>,
        pub battery_pct: Option<i16>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum TripwireEventType {
        Engine,
        ManualReport,
        Tamper,
        Heartbeat,
        Unknown,
    }

    /// One decoded Kinéis message.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct TripwireAlert {
        pub id: Uuid,
        pub tripwire_id: Option<Uuid>,
        pub node_id: i32,
        pub event_type: TripwireEventType,
        pub event_ts: DateTime<Utc>,
        pub received_at: DateTime<Utc>,
        pub peak_sound: i32,
        pub duration_s: i32,
        pub light: i32,
        pub tamper: bool,
        pub temperature_c: f32,
        pub battery_pct: i16,
        pub seq: i32,
        pub lat: Option<f64>,
        pub lon: Option<f64>,
        pub case_id: Option<Uuid>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum CaseStatus {
        Open,
        Assigned,
        Closed,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Outcome {
        Clear,
        Violation,
    }

    /// A case links tripwire alerts and radar/AIS events close in time and place.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Case {
        pub id: Uuid,
        pub status: CaseStatus,
        pub risk_level: RiskLevel,
        pub lat: f64,
        pub lon: f64,
        pub summary: String,
        pub opened_at: DateTime<Utc>,
        pub updated_at: DateTime<Utc>,
        pub assigned_to: Option<Uuid>,
        pub outcome: Option<Outcome>,
        pub event_ids: Vec<Uuid>,
        pub alert_ids: Vec<Uuid>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum ReportStatus {
        Pending,
        Ready,
        Failed,
    }

    /// Counts over a vessel's whole known history.
    #[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
    pub struct VesselHistory {
        pub mmsi: Mmsi,
        pub total_events: i64,
        pub jammed: i64,
        pub suspicious: i64,
        pub dark: i64,
        pub gaps: i64,
        pub past_violations: i64,
        pub past_clears: i64,
        /// Where the anomalies happened (H3 res 4 cell + count).
        pub hotspots: Vec<Hotspot>,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Hotspot {
        pub h3: String,
        pub lat: f64,
        pub lon: f64,
        pub count: i64,
    }

    /// Everything behind a report's verdict.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct ReportEvidence {
        pub vessel: Option<Vessel>,
        pub positions_in_window: i64,
        pub events: Vec<VesselEvent>,
        pub radar_checks: Vec<RadarCheck>,
        pub history: VesselHistory,
        /// Honest statements about what the data can't show.
        pub data_limits: Vec<String>,
    }

    /// A per-voyage screening report.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Report {
        pub id: Uuid,
        pub org_id: Uuid,
        pub mmsi: Mmsi,
        pub from: DateTime<Utc>,
        pub to: DateTime<Utc>,
        pub status: ReportStatus,
        pub verdict: Option<Verdict>,
        pub risk_score: Option<i32>,
        pub risk_level: Option<RiskLevel>,
        /// Plain-language reasons, most important first.
        pub explanation: Vec<String>,
        pub evidence: Option<ReportEvidence>,
        pub outcome: Option<Outcome>,
        pub created_at: DateTime<Utc>,
        pub completed_at: Option<DateTime<Utc>>,
        pub error: Option<String>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
    #[serde(rename_all = "snake_case")]
    pub enum Role {
        Viewer,
        Analyst,
        Admin,
        /// Carpathum Grid operators (rule tuning, all orgs).
        Superadmin,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum OrgKind {
        /// Insurers, P&I clubs, brokers.
        Commercial,
        /// Border Police, Customs: also get tripwires and cases.
        Public,
    }

    /// Real-time messages pushed over the WebSocket.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "type", content = "data", rename_all = "snake_case")]
    pub enum WsEvent {
        Positions(Vec<LivePosition>),
        EventClassified(VesselEvent),
        TripwireAlert(TripwireAlert),
        CaseUpdated(Case),
        ReportReady { id: Uuid, org_id: Uuid, mmsi: Mmsi, verdict: Option<Verdict> },
        RadarCheckDone { id: Uuid, status: RadarCheckStatus, detections: usize },
    }
}

impl BBox {
    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        lat >= self.min_lat && lat <= self.max_lat && lon >= self.min_lon && lon <= self.max_lon
    }

    /// Square-ish box of `half_km` around a point.
    pub fn around(lat: f64, lon: f64, half_km: f64) -> Self {
        let dlat = half_km / 111.32;
        let dlon = half_km / (111.32 * lat.to_radians().cos().max(0.01));
        BBox { min_lon: lon - dlon, min_lat: lat - dlat, max_lon: lon + dlon, max_lat: lat + dlat }
    }
}

impl RiskLevel {
    pub fn from_score(score: i32) -> Self {
        match score {
            s if s >= 75 => RiskLevel::Critical,
            s if s >= 50 => RiskLevel::High,
            s if s >= 25 => RiskLevel::Medium,
            _ => RiskLevel::Low,
        }
    }
}

macro_rules! str_enum {
    ($t:ty { $($v:ident => $s:literal),* $(,)? }) => {
        impl $t {
            pub fn as_str(&self) -> &'static str {
                match self { $(Self::$v => $s),* }
            }
        }
        impl std::str::FromStr for $t {
            type Err = String;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s { $($s => Ok(Self::$v),)* other => Err(format!("unknown {}: {other}", stringify!($t))) }
            }
        }
        impl std::fmt::Display for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(self.as_str()) }
        }
    };
}

str_enum!(PositionSource { Aisstream => "aisstream", Replay => "replay", Mock => "mock" });
str_enum!(EventKind { Gap => "gap", Jump => "jump", Freeze => "freeze", RadarDark => "radar_dark", RadarMismatch => "radar_mismatch" });
str_enum!(EventClass { Pending => "pending", Jammed => "jammed", Suspicious => "suspicious", Inconclusive => "inconclusive" });
str_enum!(Verdict { Normal => "normal", Jammed => "jammed", Dark => "dark", Suspicious => "suspicious" });
str_enum!(RiskLevel { Low => "low", Medium => "medium", High => "high", Critical => "critical" });
str_enum!(RadarCheckStatus { Pending => "pending", Done => "done", NoPass => "no_pass", Failed => "failed" });
str_enum!(TripwireEventType { Engine => "engine", ManualReport => "manual_report", Tamper => "tamper", Heartbeat => "heartbeat", Unknown => "unknown" });
str_enum!(CaseStatus { Open => "open", Assigned => "assigned", Closed => "closed" });
str_enum!(Outcome { Clear => "clear", Violation => "violation" });
str_enum!(ReportStatus { Pending => "pending", Ready => "ready", Failed => "failed" });
str_enum!(Role { Viewer => "viewer", Analyst => "analyst", Admin => "admin", Superadmin => "superadmin" });
str_enum!(OrgKind { Commercial => "commercial", Public => "public" });
