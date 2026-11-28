//! GPSJam.org daily interference (H3 resolution-4 cells, from aircraft ADS-B).

use chrono::NaiveDate;
use domain::BBox;

pub const DEFAULT_BASE: &str = "https://gpsjam.org/data";

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub h3: u64,
    pub good: i32,
    pub bad: i32,
    pub lat: f64,
    pub lon: f64,
}

/// Download one day's CSV (`hex,count_good_aircraft,count_bad_aircraft`) and keep
/// only cells whose centre lies in `area`. `Ok(None)` when the day isn't published yet.
pub async fn fetch_day(http: &reqwest::Client, base: &str, day: NaiveDate, area: &BBox) -> anyhow::Result<Option<Vec<Cell>>> {
    let url = format!("{base}/{day}-h3_4.csv");
    let resp = http.get(&url).send().await?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let body = resp.error_for_status()?.text().await?;
    Ok(Some(parse_csv(&body, area)))
}

pub fn parse_csv(body: &str, area: &BBox) -> Vec<Cell> {
    let mut lines = body.lines();
    let header: Vec<&str> = lines.next().unwrap_or_default().split(',').map(str::trim).collect();
    let col = |name: &str, fallback: usize| header.iter().position(|h| *h == name).unwrap_or(fallback);
    let (ih, ig, ib) = (col("hex", 0), col("count_good_aircraft", 1), col("count_bad_aircraft", 2));
    lines
        .filter_map(|l| {
            let f: Vec<&str> = l.split(',').map(str::trim).collect();
            let cell: h3o::CellIndex = f.get(ih)?.parse().ok()?;
            let ll = h3o::LatLng::from(cell);
            if !area.contains(ll.lat(), ll.lng()) {
                return None;
            }
            Some(Cell { h3: u64::from(cell), good: f.get(ig)?.parse().ok()?, bad: f.get(ib)?.parse().ok()?, lat: ll.lat(), lon: ll.lng() })
        })
        .collect()
}

/// Synthetic interference for demos: a hot zone around `center`, background elsewhere.
pub fn mock_day(area: &BBox, center: (f64, f64), radius_km: f64, seed: u64) -> Vec<Cell> {
    use rand::{Rng, SeedableRng};
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    let mut out = Vec::new();
    let mut lat = area.min_lat;
    while lat <= area.max_lat {
        let mut lon = area.min_lon;
        while lon <= area.max_lon {
            if let Ok(ll) = h3o::LatLng::new(lat, lon) {
                let cell = ll.to_cell(h3o::Resolution::Four);
                let c = h3o::LatLng::from(cell);
                let d = domain::geo::haversine_m(c.lat(), c.lng(), center.0, center.1) / 1000.0;
                let total = rng.gen_range(5..40);
                let bad = if d < radius_km { (total as f64 * rng.gen_range(0.3..0.8)) as i32 } else { (total as f64 * rng.gen_range(0.0..0.04)) as i32 };
                out.push(Cell { h3: u64::from(cell), good: total - bad, bad, lat: c.lat(), lon: c.lng() });
            }
            lon += 0.25;
        }
        lat += 0.2;
    }
    out.sort_by_key(|c| c.h3);
    out.dedup_by_key(|c| c.h3);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_filters() {
        let area = BBox { min_lon: 27.0, min_lat: 40.5, max_lon: 42.0, max_lat: 47.5 };
        let inside = h3o::LatLng::new(44.0, 31.0).unwrap().to_cell(h3o::Resolution::Four);
        let outside = h3o::LatLng::new(52.0, 13.0).unwrap().to_cell(h3o::Resolution::Four);
        let csv = format!("hex,count_good_aircraft,count_bad_aircraft\n{inside},10,5\n{outside},3,0\n");
        let cells = parse_csv(&csv, &area);
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].bad, 5);
    }

    /// Hits the real gpsjam.org (run with `cargo test -- --ignored`).
    /// Guards against the server's gzip Content-Encoding.
    #[tokio::test]
    #[ignore]
    async fn real_gpsjam_day_parses() {
        let http = reqwest::Client::new();
        let day = chrono::Utc::now().date_naive() - chrono::Duration::days(2);
        let black_sea = BBox { min_lon: 27.2, min_lat: 40.8, max_lon: 42.0, max_lat: 47.0 };
        let cells = fetch_day(&http, DEFAULT_BASE, day, &black_sea).await.unwrap().expect("day published");
        assert!(cells.len() > 20, "only {} Black Sea cells", cells.len());
    }
}
