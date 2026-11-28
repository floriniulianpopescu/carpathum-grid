//! Copernicus Data Space Ecosystem: Sentinel Hub Catalog + Process APIs.
//!
//! Instead of downloading ~1 GB GRD scenes, we ask Sentinel Hub to render a
//! small sigma0 VV raster around the point of interest and find bright blobs
//! (ships) in Rust. One request costs a handful of processing units.

use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use domain::{geo, BBox};
use engine::{
    radar::{extract_blobs, Blob, EVALSCRIPT},
    Rules,
};
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::radar::Pass;

pub const TOKEN_URL: &str = "https://identity.dataspace.copernicus.eu/auth/realms/CDSE/protocol/openid-connect/token";
pub const BASE_URL: &str = "https://sh.dataspace.copernicus.eu";

pub struct SentinelHub {
    http: reqwest::Client,
    client_id: String,
    client_secret: String,
    token_url: String,
    base_url: String,
    token: Mutex<Option<(String, Instant)>>,
}

impl SentinelHub {
    pub fn new(http: reqwest::Client, client_id: String, client_secret: String) -> Self {
        Self { http, client_id, client_secret, token_url: TOKEN_URL.into(), base_url: BASE_URL.into(), token: Mutex::new(None) }
    }

    async fn token(&self) -> anyhow::Result<String> {
        let mut guard = self.token.lock().await;
        if let Some((t, exp)) = guard.as_ref() {
            if Instant::now() < *exp {
                return Ok(t.clone());
            }
        }
        let resp: Value = self
            .http
            .post(&self.token_url)
            .form(&[("grant_type", "client_credentials"), ("client_id", &self.client_id), ("client_secret", &self.client_secret)])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let token = resp["access_token"].as_str().ok_or_else(|| anyhow::anyhow!("no access_token in CDSE response"))?.to_string();
        let ttl = resp["expires_in"].as_u64().unwrap_or(600).saturating_sub(60);
        *guard = Some((token.clone(), Instant::now() + Duration::from_secs(ttl)));
        Ok(token)
    }

    pub async fn passes(&self, bbox: &BBox, from: DateTime<Utc>, to: DateTime<Utc>) -> anyhow::Result<Vec<Pass>> {
        let token = self.token().await?;
        let body = json!({
            "bbox": [bbox.min_lon, bbox.min_lat, bbox.max_lon, bbox.max_lat],
            "datetime": format!("{}/{}", from.to_rfc3339_opts(chrono::SecondsFormat::Secs, true), to.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)),
            "collections": ["sentinel-1-grd"],
            "limit": 50,
        });
        let resp: Value = self
            .http
            .post(format!("{}/api/v1/catalog/1.0.0/search", self.base_url))
            .bearer_auth(token)
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let feats = resp["features"].as_array().cloned().unwrap_or_default();
        Ok(feats
            .iter()
            .filter_map(|f| {
                let at = f.pointer("/properties/datetime")?.as_str()?.parse::<DateTime<Utc>>().ok()?;
                Some(Pass { at, scene_id: f["id"].as_str().unwrap_or_default().to_string() })
            })
            .collect())
    }

    pub async fn detect(&self, bbox: &BBox, pass: &Pass, rules: &Rules) -> anyhow::Result<Vec<Blob>> {
        let token = self.token().await?;
        let (w, h) = raster_size(bbox, rules.radar_raster_px);
        let t0 = pass.at - chrono::Duration::minutes(2);
        let t1 = pass.at + chrono::Duration::minutes(2);
        let body = json!({
            "input": {
                "bounds": {
                    "bbox": [bbox.min_lon, bbox.min_lat, bbox.max_lon, bbox.max_lat],
                    "properties": { "crs": "http://www.opengis.net/def/crs/EPSG/0/4326" }
                },
                "data": [{
                    "type": "sentinel-1-grd",
                    "dataFilter": {
                        "timeRange": { "from": t0.to_rfc3339(), "to": t1.to_rfc3339() },
                        "acquisitionMode": "IW",
                        "resolution": "HIGH"
                    },
                    "processing": { "orthorectify": true, "demInstance": "COPERNICUS", "backCoeff": "SIGMA0_ELLIPSOID" }
                }]
            },
            "output": {
                "width": w,
                "height": h,
                "responses": [{ "identifier": "default", "format": { "type": "image/png" } }]
            },
            "evalscript": EVALSCRIPT,
        });
        let resp = self.http.post(format!("{}/api/v1/process", self.base_url)).bearer_auth(token).header("Accept", "image/png").json(&body).send().await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            anyhow::bail!("sentinel hub process {status}: {}", text.chars().take(300).collect::<String>());
        }
        let png = resp.bytes().await?;
        let (raster, rw, rh) = decode_gray(&png)?;
        Ok(extract_blobs(&raster, rw, rh, bbox, rules.radar_threshold_db, rules.radar_min_pixels)
            .into_iter()
            .filter(|b| b.pixels <= rules.radar_max_pixels)
            .collect())
    }
}

/// Keep pixels roughly square in metres, longest side = `max_px`.
pub fn raster_size(b: &BBox, max_px: u32) -> (u32, u32) {
    let mid = (b.min_lat + b.max_lat) / 2.0;
    let w_m = geo::haversine_m(mid, b.min_lon, mid, b.max_lon);
    let h_m = geo::haversine_m(b.min_lat, b.min_lon, b.max_lat, b.min_lon);
    let max_px = max_px.clamp(16, 2500) as f64;
    if w_m >= h_m {
        (max_px as u32, ((h_m / w_m) * max_px).round().max(16.0) as u32)
    } else {
        (((w_m / h_m) * max_px).round().max(16.0) as u32, max_px as u32)
    }
}

/// First channel of an 8-bit PNG as a grayscale raster.
pub fn decode_gray(bytes: &[u8]) -> anyhow::Result<(Vec<u8>, usize, usize)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf)?;
    let (w, h) = (info.width as usize, info.height as usize);
    let channels = info.color_type.samples();
    let data = &buf[..info.buffer_size()];
    let gray = if channels == 1 { data.to_vec() } else { data.chunks_exact(channels).map(|px| px[0]).collect() };
    anyhow::ensure!(gray.len() == w * h, "unexpected PNG layout");
    Ok((gray, w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_roundtrip() {
        let (w, h) = (4u32, 3u32);
        let data: Vec<u8> = (0..12).collect();
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w, h);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&data).unwrap();
        }
        let (g, rw, rh) = decode_gray(&out).unwrap();
        assert_eq!((rw, rh), (4, 3));
        assert_eq!(g, data);
    }

    #[test]
    fn raster_is_square_in_metres() {
        let b = BBox::around(44.0, 30.0, 15.0);
        let (w, h) = raster_size(&b, 750);
        assert!((w as i32 - h as i32).abs() < 10, "{w}x{h}");
    }
}
