//! Turning a Sentinel-1 backscatter raster into vessel detections, and
//! matching those detections against AIS.

use chrono::{DateTime, Utc};
use domain::{geo, BBox, Mmsi};

/// Raster encoding agreed with the Sentinel Hub evalscript:
/// `u8 = clamp((sigma0_dB + 30) * 255 / 40)`, so 0 = -30 dB, 255 = +10 dB.
pub const DB_MIN: f64 = -30.0;
pub const DB_SPAN: f64 = 40.0;

pub fn u8_to_db(v: u8) -> f64 {
    v as f64 / 255.0 * DB_SPAN + DB_MIN
}

pub fn db_to_u8(db: f64) -> u8 {
    (((db - DB_MIN) * 255.0 / DB_SPAN).round()).clamp(0.0, 255.0) as u8
}

/// The evalscript sent to Sentinel Hub. Returns sigma0 VV in dB, scaled to u8,
/// and 0 where there is no data.
pub const EVALSCRIPT: &str = r#"//VERSION=3
function setup() {
  return { input: [{ bands: ["VV", "dataMask"] }], output: { bands: 1, sampleType: "UINT8" } };
}
function evaluatePixel(s) {
  if (s.dataMask === 0 || s.VV <= 0) return [0];
  const db = 10 * Math.log(s.VV) / Math.LN10;
  return [Math.max(1, Math.min(255, Math.round((db + 30) * 255 / 40)))];
}"#;

#[derive(Debug, Clone, PartialEq)]
pub struct Blob {
    pub lat: f64,
    pub lon: f64,
    pub peak_db: f64,
    pub pixels: usize,
}

/// Connected bright regions (8-connected) above `threshold_db`. Row 0 is north.
pub fn extract_blobs(raster: &[u8], width: usize, height: usize, bbox: &BBox, threshold_db: f64, min_pixels: usize) -> Vec<Blob> {
    assert_eq!(raster.len(), width * height, "raster size mismatch");
    let thr = db_to_u8(threshold_db);
    let mut seen = vec![false; raster.len()];
    let mut blobs = Vec::new();
    let mut stack = Vec::new();

    for start in 0..raster.len() {
        if seen[start] || raster[start] < thr {
            continue;
        }
        let (mut sx, mut sy, mut n, mut peak) = (0.0f64, 0.0f64, 0usize, 0u8);
        stack.push(start);
        seen[start] = true;
        while let Some(i) = stack.pop() {
            let (x, y) = (i % width, i / width);
            sx += x as f64;
            sy += y as f64;
            n += 1;
            peak = peak.max(raster[i]);
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < 0 || ny < 0 || nx >= width as i64 || ny >= height as i64 {
                        continue;
                    }
                    let j = ny as usize * width + nx as usize;
                    if !seen[j] && raster[j] >= thr {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        if n >= min_pixels {
            let cx = (sx / n as f64 + 0.5) / width as f64;
            let cy = (sy / n as f64 + 0.5) / height as f64;
            blobs.push(Blob {
                lon: bbox.min_lon + cx * (bbox.max_lon - bbox.min_lon),
                lat: bbox.max_lat - cy * (bbox.max_lat - bbox.min_lat),
                peak_db: u8_to_db(peak),
                pixels: n,
            });
        }
    }
    blobs
}

/// Result of matching one detection.
#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    pub mmsi: Option<Mmsi>,
    pub distance_m: Option<f64>,
}

/// Greedy nearest-first one-to-one matching of detections to AIS positions.
/// `ais` = positions interpolated to the radar acquisition time.
pub fn match_detections(dets: &[(f64, f64)], ais: &[(Mmsi, f64, f64)], max_m: f64) -> Vec<Match> {
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (di, &(dlat, dlon)) in dets.iter().enumerate() {
        for (ai, &(_, alat, alon)) in ais.iter().enumerate() {
            let d = geo::haversine_m(dlat, dlon, alat, alon);
            if d <= max_m {
                pairs.push((d, di, ai));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = vec![Match { mmsi: None, distance_m: None }; dets.len()];
    let mut ais_used = vec![false; ais.len()];
    for (d, di, ai) in pairs {
        if out[di].mmsi.is_none() && !ais_used[ai] {
            out[di] = Match { mmsi: Some(ais[ai].0), distance_m: Some(d) };
            ais_used[ai] = true;
        }
    }
    out
}

/// Linear interpolation of a track at time `t`; `None` if the nearest fixes
/// around `t` are more than `max_gap_s` apart (we'd be guessing).
pub fn interpolate(track: &[(DateTime<Utc>, f64, f64)], t: DateTime<Utc>, max_gap_s: i64) -> Option<(f64, f64)> {
    let idx = track.partition_point(|p| p.0 <= t);
    match (idx.checked_sub(1).map(|i| track[i]), track.get(idx).copied()) {
        (Some(a), Some(b)) => {
            let span = (b.0 - a.0).num_seconds();
            if span > max_gap_s {
                return None;
            }
            let f = if span == 0 { 0.0 } else { (t - a.0).num_seconds() as f64 / span as f64 };
            Some((a.1 + (b.1 - a.1) * f, a.2 + (b.2 - a.2) * f))
        }
        (Some(a), None) if (t - a.0).num_seconds() <= max_gap_s / 2 => Some((a.1, a.2)),
        (None, Some(b)) if (b.0 - t).num_seconds() <= max_gap_s / 2 => Some((b.1, b.2)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_encoding_roundtrip() {
        for db in [-30.0, -15.0, -6.0, 0.0, 10.0] {
            assert!((u8_to_db(db_to_u8(db)) - db).abs() < 0.1);
        }
    }

    #[test]
    fn finds_two_ships_in_dark_sea() {
        let (w, h) = (100, 100);
        let mut r = vec![db_to_u8(-20.0); w * h];
        for (x, y) in [(10, 10), (11, 10), (10, 11), (80, 50), (81, 50), (80, 51), (81, 51)] {
            r[y * w + x] = db_to_u8(0.0);
        }
        r[5 * w + 90] = db_to_u8(0.0); // single noisy pixel, filtered
        let bbox = BBox { min_lon: 30.0, min_lat: 43.0, max_lon: 31.0, max_lat: 44.0 };
        let blobs = extract_blobs(&r, w, h, &bbox, -6.0, 2);
        assert_eq!(blobs.len(), 2);
        assert!(blobs[0].lat > 43.8 && blobs[0].lon < 30.2);
    }

    #[test]
    fn one_to_one_matching() {
        let dets = [(43.0, 30.0), (43.0, 30.001)];
        let ais = [(111, 43.0, 30.0005)];
        let m = match_detections(&dets, &ais, 1500.0);
        assert_eq!(m.iter().filter(|m| m.mmsi.is_some()).count(), 1);
    }

    #[test]
    fn interpolation() {
        let t0 = DateTime::from_timestamp(0, 0).unwrap();
        let track = [(t0, 0.0, 0.0), (t0 + chrono::Duration::seconds(100), 1.0, 2.0)];
        let p = interpolate(&track, t0 + chrono::Duration::seconds(50), 600).unwrap();
        assert!((p.0 - 0.5).abs() < 1e-9 && (p.1 - 1.0).abs() < 1e-9);
        assert!(interpolate(&track, t0 + chrono::Duration::seconds(5000), 600).is_none());
    }
}
