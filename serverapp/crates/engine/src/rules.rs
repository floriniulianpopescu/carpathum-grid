use serde::{Deserialize, Serialize};

/// All tunable thresholds. Stored as JSON in the `engine_rules` table so
/// inspection outcomes can tune them without a redeploy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    // --- per-ship anomaly detection ---
    /// Implied speed above this (knots) counts as an impossible jump.
    pub max_speed_kn: f64,
    /// Ignore jumps shorter than this (GPS noise).
    pub min_jump_m: f64,
    /// Don't raise a second jump for the same ship within this many minutes.
    pub jump_cooldown_min: i64,
    /// Position must stay within this many metres...
    pub freeze_max_move_m: f64,
    /// ...for at least this long...
    pub freeze_min_minutes: i64,
    /// ...while the ship reports at least this speed (knots).
    pub freeze_min_sog: f64,
    /// Silence longer than this (minutes) is a gap.
    pub gap_minutes: i64,
    /// Don't flag gaps for ships last seen within this distance of the area edge.
    pub gap_edge_margin_km: f64,

    // --- victim vs liar ---
    pub neighbour_radius_km: f64,
    /// Half-width of the time window (minutes) around an anomaly.
    pub neighbour_window_min: i64,
    pub min_neighbours: i32,
    /// At least this share of neighbours affected => area jamming (victim).
    pub jammed_ratio: f64,
    /// At most this share affected => ship-specific (liar).
    pub liar_ratio: f64,
    /// GPSJam share of bad aircraft that counts as "high interference".
    pub gpsjam_high_pct: f64,

    // --- radar ---
    /// Look for a Sentinel-1 pass within ± this many hours of an event.
    pub radar_window_h: i64,
    /// Half size of the radar box around an event (km).
    pub radar_half_km: f64,
    /// A radar target within this distance of an AIS position is a match.
    pub radar_match_m: f64,
    /// Backscatter threshold for a ship pixel (dB, sigma0 VV).
    pub radar_threshold_db: f64,
    pub radar_min_pixels: usize,
    /// Larger blobs are land, coast or ice, not ships.
    pub radar_max_pixels: usize,
    /// Output raster size (pixels per side) requested from Sentinel Hub.
    pub radar_raster_px: u32,

    // --- linking tripwires with radar ---
    pub link_radius_km: f64,
    pub link_window_h: i64,

    // --- scoring weights (0-100 scale) ---
    pub w_suspicious: i32,
    pub w_radar_mismatch: i32,
    pub w_dark_gap: i32,
    pub w_jammed: i32,
    pub w_inconclusive: i32,
    pub w_past_violation: i32,
    pub w_radar_confirmed: i32,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            max_speed_kn: 50.0,
            min_jump_m: 5_000.0,
            jump_cooldown_min: 30,
            freeze_max_move_m: 15.0,
            freeze_min_minutes: 10,
            freeze_min_sog: 3.0,
            gap_minutes: 60,
            gap_edge_margin_km: 15.0,

            neighbour_radius_km: 30.0,
            neighbour_window_min: 15,
            min_neighbours: 3,
            jammed_ratio: 0.5,
            liar_ratio: 0.2,
            gpsjam_high_pct: 0.10,

            radar_window_h: 12,
            radar_half_km: 15.0,
            radar_match_m: 1_500.0,
            radar_threshold_db: -6.0,
            radar_min_pixels: 2,
            radar_max_pixels: 150,
            radar_raster_px: 750,

            link_radius_km: 15.0,
            link_window_h: 6,

            w_suspicious: 35,
            w_radar_mismatch: 40,
            w_dark_gap: 20,
            w_jammed: 3,
            w_inconclusive: 8,
            w_past_violation: 25,
            w_radar_confirmed: -10,
        }
    }
}
