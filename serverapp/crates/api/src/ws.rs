//! Real-time push over WebSocket.
//!
//! Connect to `/v1/ws?token=<access token or API key>`. Server events are JSON
//! `{"type": "...", "data": ...}` (see `WsEvent`). Client messages:
//!
//! * `{"op": "subscribe", "positions": true, "bbox": [min_lon, min_lat, max_lon, max_lat]}`:
//!   live positions in a box (omit `bbox` for everything).
//! * `{"op": "subscribe", "positions": false}` to stop positions.
//! * `{"op": "ping"}`

use std::sync::Arc;

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    http::HeaderMap,
    response::Response,
};
use domain::{BBox, OrgKind, Role, WsEvent};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

use crate::{
    auth::{authenticate, Principal},
    error::{ApiError, ApiResult},
    AppState,
};

#[derive(Deserialize)]
pub struct WsQuery {
    pub token: Option<String>,
}

#[derive(Deserialize)]
struct ClientMsg {
    op: String,
    positions: Option<bool>,
    bbox: Option<[f64; 4]>,
}

pub async fn handler(ws: WebSocketUpgrade, State(s): State<AppState>, Query(q): Query<WsQuery>, headers: HeaderMap) -> ApiResult<Response> {
    let cred = q
        .token
        .or_else(|| headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(String::from))
        .ok_or(ApiError::Unauthorized)?;
    let p = authenticate(&s, &cred).await?;
    Ok(ws.max_message_size(64 * 1024).on_upgrade(move |socket| session(socket, s, p)))
}

struct Sub {
    positions: bool,
    bbox: Option<BBox>,
}

async fn session(socket: WebSocket, s: AppState, p: Principal) {
    let (mut tx, mut rx) = socket.split();
    let mut bus = s.bus.subscribe();
    let mut sub = Sub { positions: false, bbox: None };
    let hello = json!({ "type": "hello", "data": { "org_id": p.org_id, "role": p.role, "version": s.info.version } });
    if tx.send(Message::Text(hello.to_string().into())).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            incoming = rx.next() => match incoming {
                Some(Ok(Message::Text(t))) => {
                    let reply = match serde_json::from_str::<ClientMsg>(t.as_str()) {
                        Ok(m) if m.op == "subscribe" => {
                            if let Some(pos) = m.positions { sub.positions = pos; }
                            sub.bbox = m.bbox.map(|b| BBox { min_lon: b[0], min_lat: b[1], max_lon: b[2], max_lat: b[3] });
                            json!({"type": "subscribed", "data": {"positions": sub.positions, "bbox": m.bbox}})
                        }
                        Ok(m) if m.op == "ping" => json!({"type": "pong"}),
                        _ => json!({"type": "error", "data": "unknown message"}),
                    };
                    if tx.send(Message::Text(reply.to_string().into())).await.is_err() { break; }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {}
            },
            ev = bus.recv() => match ev {
                Ok(ev) => {
                    if let Some(text) = render(&ev, &p, &sub) {
                        if tx.send(Message::Text(text.into())).await.is_err() { break; }
                    }
                }
                Err(RecvError::Lagged(n)) => tracing::debug!(n, "ws client lagged"),
                Err(RecvError::Closed) => break,
            },
        }
    }
}

/// Serialize an event for this client, or `None` if it shouldn't see it.
fn render(ev: &Arc<WsEvent>, p: &Principal, sub: &Sub) -> Option<String> {
    let public = p.org_kind == OrgKind::Public || p.role == Role::Superadmin;
    match ev.as_ref() {
        WsEvent::Positions(list) => {
            if !sub.positions {
                return None;
            }
            match &sub.bbox {
                None => serde_json::to_string(ev.as_ref()).ok(),
                Some(b) => {
                    let inside: Vec<_> = list.iter().filter(|x| b.contains(x.lat, x.lon)).cloned().collect();
                    (!inside.is_empty()).then(|| serde_json::to_string(&WsEvent::Positions(inside)).ok()).flatten()
                }
            }
        }
        WsEvent::TripwireAlert(_) | WsEvent::CaseUpdated(_) if !public => None,
        WsEvent::ReportReady { org_id, .. } if *org_id != p.org_id && p.role != Role::Superadmin => None,
        _ => serde_json::to_string(ev.as_ref()).ok(),
    }
}
