//! Live AIS from aisstream.io over WebSocket.

use std::path::PathBuf;

use chrono::{DateTime, NaiveDateTime, Utc};
use domain::{AisPosition, BBox, PositionSource, VesselStatic};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use tokio_tungstenite::tungstenite::Message;

use crate::{Backoff, IngestMsg, Tx};

pub const URL: &str = "wss://stream.aisstream.io/v0/stream";

pub struct Config {
    pub api_key: String,
    pub boxes: Vec<BBox>,
    /// Append every raw message to this NDJSON file (for replay later).
    pub record_to: Option<PathBuf>,
}

/// Run forever, reconnecting with backoff.
pub async fn run(cfg: Config, tx: Tx) {
    let mut backoff = Backoff::new();
    let mut recorder = match &cfg.record_to {
        Some(p) => match tokio::fs::OpenOptions::new().create(true).append(true).open(p).await {
            Ok(f) => Some(tokio::io::BufWriter::new(f)),
            Err(e) => {
                tracing::error!(error = %e, path = %p.display(), "cannot open AIS record file");
                None
            }
        },
        None => None,
    };
    loop {
        match session(&cfg, &tx, &mut recorder, &mut backoff).await {
            Ok(()) => tracing::warn!("aisstream closed the connection"),
            Err(e) => tracing::warn!(error = %e, "aisstream session failed"),
        }
        if tx.is_closed() {
            return;
        }
        backoff.wait().await;
    }
}

async fn session(cfg: &Config, tx: &Tx, recorder: &mut Option<tokio::io::BufWriter<tokio::fs::File>>, backoff: &mut Backoff) -> anyhow::Result<()> {
    let (mut ws, _) = tokio_tungstenite::connect_async(URL).await?;
    let boxes: Vec<Value> = cfg.boxes.iter().map(|b| json!([[b.min_lat, b.min_lon], [b.max_lat, b.max_lon]])).collect();
    let sub = json!({
        "APIKey": cfg.api_key,
        "BoundingBoxes": boxes,
        "FilterMessageTypes": ["PositionReport", "StandardClassBPositionReport", "ExtendedClassBPositionReport", "ShipStaticData", "StaticDataReport"],
    });
    ws.send(Message::Text(sub.to_string().into())).await?;
    tracing::info!(boxes = cfg.boxes.len(), "aisstream subscribed");

    let mut n: u64 = 0;
    while let Some(msg) = ws.next().await {
        let bytes = match msg? {
            Message::Text(t) => t.as_bytes().to_vec(),
            Message::Binary(b) => b.to_vec(),
            Message::Ping(p) => {
                ws.send(Message::Pong(p)).await?;
                continue;
            }
            Message::Close(f) => {
                tracing::warn!(?f, "aisstream close frame");
                break;
            }
            _ => continue,
        };
        if n == 0 {
            backoff.reset();
        }
        n += 1;
        if let Some(r) = recorder.as_mut() {
            r.write_all(&bytes).await?;
            r.write_all(b"\n").await?;
            if n.is_multiple_of(500) {
                r.flush().await?;
            }
        }
        let Ok(v) = serde_json::from_slice::<Value>(&bytes) else { continue };
        if let Some(err) = v.get("error") {
            anyhow::bail!("aisstream error: {err}");
        }
        for m in parse(&v, PositionSource::Aisstream) {
            if tx.send(m).await.is_err() {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Parse one aisstream JSON message (also used for replay files).
pub fn parse(v: &Value, source: PositionSource) -> Vec<IngestMsg> {
    let mut out = Vec::with_capacity(2);
    let Some(kind) = v.get("MessageType").and_then(Value::as_str) else { return out };
    let meta = v.get("MetaData");
    let body = v.get("Message").and_then(|m| m.get(kind));
    let Some(body) = body else { return out };
    let mmsi = body.get("UserID").and_then(Value::as_i64).or_else(|| meta.and_then(|m| m.get("MMSI")).and_then(Value::as_i64));
    let Some(mmsi) = mmsi.filter(|m| (100_000_000..=999_999_999).contains(m)) else { return out };
    let ts = meta.and_then(|m| m.get("time_utc")).and_then(Value::as_str).and_then(parse_time).unwrap_or_else(Utc::now);
    let f = |k: &str| body.get(k).and_then(Value::as_f64);

    match kind {
        "PositionReport" | "StandardClassBPositionReport" | "ExtendedClassBPositionReport" => {
            if body.get("Valid").and_then(Value::as_bool) == Some(false) {
                return out;
            }
            let (Some(lat), Some(lon)) = (f("Latitude"), f("Longitude")) else { return out };
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) || (lat == 0.0 && lon == 0.0) {
                return out;
            }
            out.push(IngestMsg::Position(AisPosition {
                mmsi,
                ts,
                lat,
                lon,
                sog: f("Sog").filter(|s| *s < 102.2).map(|x| x as f32),
                cog: f("Cog").filter(|c| *c < 360.0).map(|x| x as f32),
                heading: f("TrueHeading").filter(|h| *h < 360.0).map(|x| x as f32),
                nav_status: body.get("NavigationalStatus").and_then(Value::as_i64).map(|x| x as i16),
                source,
            }));
            // Class B "Extended" carries the name too.
            if let Some(name) = body.get("Name").and_then(Value::as_str) {
                out.push(IngestMsg::Static(VesselStatic { mmsi, name: clean(name), ..Default::default() }));
            }
        }
        "ShipStaticData" => {
            out.push(IngestMsg::Static(VesselStatic {
                mmsi,
                imo: body.get("ImoNumber").and_then(Value::as_i64).filter(|i| *i > 0),
                name: body.get("Name").and_then(Value::as_str).and_then(clean),
                callsign: body.get("CallSign").and_then(Value::as_str).and_then(clean),
                ship_type: body.get("Type").and_then(Value::as_i64).map(|x| x as i16),
                destination: body.get("Destination").and_then(Value::as_str).and_then(clean),
            }));
        }
        "StaticDataReport" => {
            let a = body.get("ReportA");
            let b = body.get("ReportB");
            out.push(IngestMsg::Static(VesselStatic {
                mmsi,
                name: a.and_then(|a| a.get("Name")).and_then(Value::as_str).and_then(clean),
                callsign: b.and_then(|b| b.get("CallSign")).and_then(Value::as_str).and_then(clean),
                ship_type: b.and_then(|b| b.get("ShipType")).and_then(Value::as_i64).map(|x| x as i16),
                ..Default::default()
            }));
        }
        _ => {}
    }
    out
}

fn clean(s: &str) -> Option<String> {
    let t = s.trim_matches(|c: char| c.is_whitespace() || c == '@').to_string();
    (!t.is_empty()).then_some(t)
}

/// aisstream uses e.g. `2024-03-05 12:00:00.123456789 +0000 UTC`.
pub fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    let main = s.split(" +").next()?.trim();
    NaiveDateTime::parse_from_str(main, "%Y-%m-%d %H:%M:%S%.f").ok().map(|n| n.and_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_position_report() {
        let v: Value = serde_json::from_str(
            r#"{"Message":{"PositionReport":{"Cog":181.2,"Latitude":44.1,"Longitude":28.7,"NavigationalStatus":0,
            "Sog":11.3,"TrueHeading":511,"UserID":273123456,"Valid":true}},"MessageType":"PositionReport",
            "MetaData":{"MMSI":273123456,"ShipName":"TEST    ","latitude":44.1,"longitude":28.7,
            "time_utc":"2026-11-28 10:15:02.437913587 +0000 UTC"}}"#,
        )
        .unwrap();
        let m = parse(&v, PositionSource::Aisstream);
        let IngestMsg::Position(p) = &m[0] else { panic!() };
        assert_eq!(p.mmsi, 273123456);
        assert_eq!(p.heading, None);
        assert_eq!(p.ts.to_rfc3339(), "2026-11-28T10:15:02.437913587+00:00");
    }

    #[test]
    fn parses_static() {
        let v: Value = serde_json::from_str(
            r#"{"Message":{"ShipStaticData":{"ImoNumber":9312345,"Name":"BLACK PEARL@@@","CallSign":"YQAB","Type":80,
            "Destination":"CONSTANTA","UserID":273123456}},"MessageType":"ShipStaticData","MetaData":{"MMSI":273123456,
            "time_utc":"2026-11-28 10:15:02 +0000 UTC"}}"#,
        )
        .unwrap();
        let IngestMsg::Static(s) = &parse(&v, PositionSource::Aisstream)[0] else { panic!() };
        assert_eq!(s.name.as_deref(), Some("BLACK PEARL"));
        assert_eq!(s.imo, Some(9312345));
    }
}
