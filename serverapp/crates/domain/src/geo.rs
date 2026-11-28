//! Small, allocation-free geodesy helpers.

const EARTH_RADIUS_M: f64 = 6_371_008.8;

/// Great-circle distance in metres (haversine).
#[inline]
pub fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = p2 - p1;
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_M * a.sqrt().asin()
}

/// Metres per second to knots.
#[inline]
pub fn mps_to_knots(v: f64) -> f64 {
    v * 1.943_844_5
}

/// Move a point `dist_m` along `bearing_deg`. Good enough for simulation.
pub fn destination(lat: f64, lon: f64, bearing_deg: f64, dist_m: f64) -> (f64, f64) {
    let d = dist_m / EARTH_RADIUS_M;
    let b = bearing_deg.to_radians();
    let p1 = lat.to_radians();
    let l1 = lon.to_radians();
    let p2 = (p1.sin() * d.cos() + p1.cos() * d.sin() * b.cos()).asin();
    let l2 = l1 + (b.sin() * d.sin() * p1.cos()).atan2(d.cos() - p1.sin() * p2.sin());
    (p2.to_degrees(), l2.to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constanta_to_sulina_is_about_140km() {
        let d = haversine_m(44.17, 28.65, 45.16, 29.72) / 1000.0;
        assert!((130.0..145.0).contains(&d), "{d}");
    }

    #[test]
    fn destination_roundtrip() {
        let (lat, lon) = destination(44.0, 30.0, 90.0, 10_000.0);
        assert!((haversine_m(44.0, 30.0, lat, lon) - 10_000.0).abs() < 1.0);
    }
}
