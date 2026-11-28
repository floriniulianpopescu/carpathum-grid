//! Replay recorded aisstream NDJSON files, either as a live-like stream or as
//! a bulk history import with timestamps shifted so the file ends "now".

use std::path::Path;

use chrono::{DateTime, Utc};
use domain::PositionSource;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::{aisstream, IngestMsg, Tx};

#[derive(Debug, Clone, Copy)]
pub enum Mode {
    /// Keep original pacing divided by `speed` (timestamps shifted to now).
    Live { speed: f64 },
    /// As fast as possible, timestamps shifted so the last message = `end`.
    Import { end: DateTime<Utc> },
}

async fn time_span(path: &Path) -> anyhow::Result<(DateTime<Utc>, DateTime<Utc>, u64)> {
    let f = tokio::fs::File::open(path).await?;
    let mut lines = BufReader::new(f).lines();
    let (mut min, mut max, mut n) = (None::<DateTime<Utc>>, None::<DateTime<Utc>>, 0u64);
    while let Some(line) = lines.next_line().await? {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(t) = v.pointer("/MetaData/time_utc").and_then(Value::as_str).and_then(aisstream::parse_time) {
            min = Some(min.map_or(t, |m| m.min(t)));
            max = Some(max.map_or(t, |m| m.max(t)));
            n += 1;
        }
    }
    match (min, max) {
        (Some(a), Some(b)) => Ok((a, b, n)),
        _ => anyhow::bail!("no timestamped aisstream messages in {}", path.display()),
    }
}

/// Returns the number of messages sent.
pub async fn run(path: &Path, mode: Mode, tx: Tx) -> anyhow::Result<u64> {
    let (first, last, total) = time_span(path).await?;
    let shift = match mode {
        Mode::Import { end } => end - last,
        Mode::Live { .. } => Utc::now() - first,
    };
    tracing::info!(file = %path.display(), total, %first, %last, shift_h = shift.num_hours(), ?mode, "replay starting");
    let start_wall = tokio::time::Instant::now();
    let f = tokio::fs::File::open(path).await?;
    let mut lines = BufReader::new(f).lines();
    let mut sent = 0u64;
    while let Some(line) = lines.next_line().await? {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        for mut m in aisstream::parse(&v, PositionSource::Replay) {
            if let IngestMsg::Position(p) = &mut m {
                let orig = p.ts;
                p.ts = orig + shift;
                if let Mode::Live { speed } = mode {
                    let due = (orig - first).num_milliseconds() as f64 / speed.max(0.01);
                    let due = start_wall + std::time::Duration::from_millis(due.max(0.0) as u64);
                    tokio::time::sleep_until(due).await;
                    // Re-stamp so the stream is "live" from the pipeline's view.
                    p.ts = Utc::now();
                }
            }
            if tx.send(m).await.is_err() {
                return Ok(sent);
            }
            sent += 1;
        }
    }
    tracing::info!(sent, "replay finished");
    Ok(sent)
}
