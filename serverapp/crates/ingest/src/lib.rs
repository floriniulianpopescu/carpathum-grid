//! Everything that brings data into the server. Sources push [`IngestMsg`]s
//! into one channel; the server's pipeline does the rest.

pub mod aisstream;
pub mod gpsjam;
pub mod kineis;
pub mod mock;
pub mod radar;
pub mod replay;
pub mod sentinel;

use chrono::{DateTime, Utc};
use domain::{AisPosition, VesselStatic};

#[derive(Debug, Clone)]
pub enum IngestMsg {
    Position(AisPosition),
    Static(VesselStatic),
    /// Raw 23-byte Kinéis payload.
    Tripwire {
        raw: Vec<u8>,
        received_at: DateTime<Utc>,
    },
}

pub type Tx = tokio::sync::mpsc::Sender<IngestMsg>;

/// Exponential backoff for reconnect loops.
pub(crate) struct Backoff(u32);

impl Backoff {
    pub fn new() -> Self {
        Self(0)
    }
    pub async fn wait(&mut self) {
        let secs = (1u64 << self.0.min(6)).min(60);
        self.0 += 1;
        tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
    }
    pub fn reset(&mut self) {
        self.0 = 0;
    }
}
