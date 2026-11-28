//! Radar providers behind one interface: real Sentinel Hub, the mock world, or disabled.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::BBox;
use engine::{radar::Blob, Rules};

use crate::{mock::MockRadar, sentinel::SentinelHub};

#[derive(Debug, Clone, PartialEq)]
pub struct Pass {
    pub at: DateTime<Utc>,
    pub scene_id: String,
}

#[derive(Clone)]
pub enum RadarProvider {
    SentinelHub(Arc<SentinelHub>),
    Mock(Arc<MockRadar>),
    Disabled,
}

impl RadarProvider {
    pub fn source(&self) -> &'static str {
        match self {
            Self::SentinelHub(_) => "sentinel_hub",
            Self::Mock(_) => "mock",
            Self::Disabled => "disabled",
        }
    }

    pub fn enabled(&self) -> bool {
        !matches!(self, Self::Disabled)
    }

    /// Sentinel-1 acquisitions over `bbox` in the window, newest first.
    pub async fn passes(&self, bbox: &BBox, from: DateTime<Utc>, to: DateTime<Utc>) -> anyhow::Result<Vec<Pass>> {
        let mut p = match self {
            Self::SentinelHub(s) => s.passes(bbox, from, to).await?,
            Self::Mock(m) => m.passes(from, to),
            Self::Disabled => vec![],
        };
        p.sort_by_key(|x| std::cmp::Reverse(x.at));
        p.dedup_by(|a, b| (a.at - b.at).num_seconds().abs() < 60);
        Ok(p)
    }

    /// Vessel-like targets in `bbox` at one pass.
    pub async fn detect(&self, bbox: &BBox, pass: &Pass, rules: &Rules) -> anyhow::Result<Vec<Blob>> {
        match self {
            Self::SentinelHub(s) => s.detect(bbox, pass, rules).await,
            Self::Mock(m) => Ok(m.detect(bbox, pass)),
            Self::Disabled => Ok(vec![]),
        }
    }
}
