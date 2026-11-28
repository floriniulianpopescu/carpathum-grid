//! Kinéis tripwire messages from the All Things Talk / Verhaert Connect MQTT broker.

use std::time::Duration;

use base64::Engine;
use chrono::Utc;
use kineis_codec::PAYLOAD_LEN;
use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS, Transport};
use serde_json::Value;

use crate::{Backoff, IngestMsg, Tx};

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub client_id: String,
    /// e.g. `device/<deviceId>/asset/+/feed`
    pub topics: Vec<String>,
    pub tls: bool,
}

pub async fn run(cfg: Config, tx: Tx) {
    let mut backoff = Backoff::new();
    loop {
        let mut opts = MqttOptions::new(&cfg.client_id, &cfg.host, cfg.port);
        opts.set_credentials(&cfg.username, &cfg.password);
        opts.set_keep_alive(Duration::from_secs(30));
        opts.set_clean_session(false);
        if cfg.tls {
            opts.set_transport(Transport::tls_with_default_config());
        }
        let (client, mut events) = AsyncClient::new(opts, 64);
        for t in &cfg.topics {
            if let Err(e) = client.subscribe(t, QoS::AtLeastOnce).await {
                tracing::error!(error = %e, topic = t, "mqtt subscribe failed");
            }
        }
        tracing::info!(host = cfg.host, topics = ?cfg.topics, "kinéis mqtt connecting");
        loop {
            match events.poll().await {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    backoff.reset();
                    tracing::info!("kinéis mqtt connected");
                }
                Ok(Event::Incoming(Packet::Publish(p))) => match extract_payload(&p.payload) {
                    Some(raw) => {
                        tracing::info!(topic = p.topic, hex = hex::encode(&raw), "kinéis message");
                        if tx.send(IngestMsg::Tripwire { raw, received_at: Utc::now() }).await.is_err() {
                            return;
                        }
                    }
                    None => tracing::debug!(topic = p.topic, len = p.payload.len(), "mqtt message without a 23-byte payload"),
                },
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!(error = %e, "kinéis mqtt error, reconnecting");
                    break;
                }
            }
        }
        backoff.wait().await;
    }
}

/// Find the 23 raw bytes in whatever shape the platform delivers them:
/// raw binary, hex/base64 text, or JSON (`{"value": "..."}`, `RAW_DATA`, nested).
pub fn extract_payload(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() == PAYLOAD_LEN {
        return Some(bytes.to_vec());
    }
    let text = std::str::from_utf8(bytes).ok()?.trim();
    if let Ok(v) = serde_json::from_str::<Value>(text) {
        return from_json(&v);
    }
    decode_text(text)
}

fn from_json(v: &Value) -> Option<Vec<u8>> {
    match v {
        Value::String(s) => decode_text(s),
        Value::Object(map) => {
            for key in ["RAW_DATA", "raw_data", "rawData", "value", "data", "payload", "raw"] {
                if let Some(found) = map.get(key).and_then(from_json) {
                    return Some(found);
                }
            }
            map.values().find_map(from_json)
        }
        Value::Array(items) => {
            // Some platforms send byte arrays.
            let as_bytes: Option<Vec<u8>> = items.iter().map(|x| x.as_u64().filter(|b| *b < 256).map(|b| b as u8)).collect();
            as_bytes.filter(|b| b.len() == PAYLOAD_LEN).or_else(|| items.iter().find_map(from_json))
        }
        _ => None,
    }
}

fn decode_text(s: &str) -> Option<Vec<u8>> {
    let s = s.trim().trim_start_matches("0x");
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if let Ok(b) = hex::decode(&compact) {
        if b.len() == PAYLOAD_LEN {
            return Some(b);
        }
    }
    base64::engine::general_purpose::STANDARD.decode(&compact).ok().filter(|b| b.len() == PAYLOAD_LEN)
}

/// Delay before the first simulated alert after the simulation is switched on.
pub const MOCK_FIRST_AFTER_ENABLE: Duration = Duration::from_secs(30);

/// Periodic synthetic tripwire alerts for demos, sent only while `enabled` is true.
pub async fn run_mock(node_id: u16, every: Duration, mut enabled: tokio::sync::watch::Receiver<bool>, tx: Tx) {
    use kineis_codec::{EventType, TripwirePayload};
    let mut seq: u16 = 0;
    // Enabled at startup: first alert after one interval, so mock AIS/radar history exists by then.
    let mut delay = every;
    loop {
        if !*enabled.borrow_and_update() {
            if enabled.changed().await.is_err() {
                return;
            }
            delay = MOCK_FIRST_AFTER_ENABLE;
            continue;
        }
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            r = enabled.changed() => {
                if r.is_err() {
                    return;
                }
                continue;
            }
        }
        delay = every;
        seq = seq.wrapping_add(1);
        let now = Utc::now();
        let event_type = if seq.is_multiple_of(6) { EventType::Heartbeat } else { EventType::Engine };
        let p = TripwirePayload {
            event_type,
            timestamp: now.timestamp() as u32,
            peak_sound: if event_type == EventType::Engine { 600 + (seq % 7) * 40 } else { 80 },
            duration_s: if event_type == EventType::Engine { 60 + (seq % 5) * 30 } else { 0 },
            light: 8,
            tamper: false,
            temperature_c: 4.5,
            battery_pct: 92u8.saturating_sub((seq / 20) as u8),
            seq,
            node_id,
        };
        if tx.send(IngestMsg::Tripwire { raw: p.encode().to_vec(), received_at: now }).await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX: &str = "0000000001000200030004000500060007000800090010";

    #[test]
    fn shapes() {
        assert_eq!(HEX.len(), 46);
        assert!(extract_payload(HEX.as_bytes()).is_some());
        assert!(extract_payload(format!(r#"{{"at":"2026-11-28T00:00:00Z","value":"{HEX}"}}"#).as_bytes()).is_some());
        assert!(extract_payload(format!(r#"{{"value":{{"CRC_OK":true,"RAW_DATA":"{HEX}"}}}}"#).as_bytes()).is_some());
        assert!(extract_payload(&[0u8; 23]).is_some());
        assert!(extract_payload(b"hello").is_none());
    }
}
