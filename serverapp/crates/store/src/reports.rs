use chrono::{DateTime, Utc};
use domain::{Mmsi, Outcome, Report, ReportEvidence, ReportStatus, RiskLevel, Verdict};
use sqlx::types::Json;
use uuid::Uuid;

use crate::{parse_or, Result, Store};

#[derive(sqlx::FromRow)]
struct ReportRow {
    id: Uuid,
    org_id: Uuid,
    mmsi: i64,
    from_ts: DateTime<Utc>,
    to_ts: DateTime<Utc>,
    status: String,
    verdict: Option<String>,
    risk_score: Option<i32>,
    risk_level: Option<String>,
    explanation: Json<Vec<String>>,
    evidence: Option<Json<ReportEvidence>>,
    outcome: Option<String>,
    created_at: DateTime<Utc>,
    completed_at: Option<DateTime<Utc>>,
    error: Option<String>,
}

impl ReportRow {
    fn into_report(self, with_evidence: bool) -> Report {
        Report {
            id: self.id,
            org_id: self.org_id,
            mmsi: self.mmsi,
            from: self.from_ts,
            to: self.to_ts,
            status: parse_or(&self.status, ReportStatus::Failed),
            verdict: self.verdict.and_then(|v| v.parse().ok()),
            risk_score: self.risk_score,
            risk_level: self.risk_level.and_then(|v| v.parse().ok()),
            explanation: self.explanation.0,
            evidence: if with_evidence { self.evidence.map(|e| e.0) } else { None },
            outcome: self.outcome.and_then(|v| v.parse().ok()),
            created_at: self.created_at,
            completed_at: self.completed_at,
            error: self.error,
        }
    }
}

const COLS: &str = "id, org_id, mmsi, from_ts, to_ts, status, verdict, risk_score, risk_level, explanation, evidence, outcome, created_at, completed_at, error";
const COLS_LIGHT: &str =
    "id, org_id, mmsi, from_ts, to_ts, status, verdict, risk_score, risk_level, explanation, NULL::jsonb AS evidence, outcome, created_at, completed_at, error";

impl Store {
    pub async fn create_report(&self, org: Uuid, by: Option<Uuid>, mmsi: Mmsi, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Report> {
        let r: ReportRow = sqlx::query_as(&format!(
            "INSERT INTO reports (id, org_id, created_by, mmsi, from_ts, to_ts, status) VALUES ($1, $2, $3, $4, $5, $6, 'pending') RETURNING {COLS}"
        ))
        .bind(Uuid::new_v4())
        .bind(org)
        .bind(by)
        .bind(mmsi)
        .bind(from)
        .bind(to)
        .fetch_one(&self.pool)
        .await?;
        Ok(r.into_report(true))
    }

    pub async fn complete_report(
        &self,
        id: Uuid,
        verdict: Verdict,
        score: i32,
        level: RiskLevel,
        explanation: &[String],
        evidence: &ReportEvidence,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE reports SET status = 'ready', verdict = $2, risk_score = $3, risk_level = $4, explanation = $5, evidence = $6, completed_at = now()
             WHERE id = $1",
        )
        .bind(id)
        .bind(verdict.as_str())
        .bind(score)
        .bind(level.as_str())
        .bind(Json(explanation))
        .bind(Json(evidence))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn fail_report(&self, id: Uuid, error: &str) -> Result<()> {
        sqlx::query("UPDATE reports SET status = 'failed', error = $2, completed_at = now() WHERE id = $1").bind(id).bind(error).execute(&self.pool).await?;
        Ok(())
    }

    /// `org = None` means any org (superadmin).
    pub async fn report(&self, org: Option<Uuid>, id: Uuid) -> Result<Option<Report>> {
        let r: Option<ReportRow> = sqlx::query_as(&format!("SELECT {COLS} FROM reports WHERE id = $1 AND ($2::uuid IS NULL OR org_id = $2)"))
            .bind(id)
            .bind(org)
            .fetch_optional(&self.pool)
            .await?;
        Ok(r.map(|r| r.into_report(true)))
    }

    /// Listing without the (large) evidence blob.
    pub async fn reports(&self, org: Option<Uuid>, mmsi: Option<Mmsi>, limit: i64, offset: i64) -> Result<Vec<Report>> {
        let rows: Vec<ReportRow> = sqlx::query_as(&format!(
            "SELECT {COLS_LIGHT} FROM reports WHERE ($1::uuid IS NULL OR org_id = $1) AND ($2::int8 IS NULL OR mmsi = $2)
             ORDER BY created_at DESC LIMIT $3 OFFSET $4"
        ))
        .bind(org)
        .bind(mmsi)
        .bind(limit.clamp(1, 500))
        .bind(offset.max(0))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|r| r.into_report(false)).collect())
    }

    pub async fn pending_report_ids(&self) -> Result<Vec<Uuid>> {
        let rows: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM reports WHERE status = 'pending' ORDER BY created_at").fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(|r| r.0).collect())
    }

    pub async fn set_report_outcome(&self, org: Option<Uuid>, id: Uuid, outcome: Outcome, note: Option<&str>, by: Uuid) -> Result<bool> {
        let r = sqlx::query(
            "UPDATE reports SET outcome = $3, outcome_note = $4, outcome_by = $5, outcome_at = now()
             WHERE id = $1 AND ($2::uuid IS NULL OR org_id = $2) AND status = 'ready'",
        )
        .bind(id)
        .bind(org)
        .bind(outcome.as_str())
        .bind(note)
        .bind(by)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected() == 1)
    }

    /// Outcome statistics per verdict, used to tune rules.
    pub async fn outcome_stats(&self) -> Result<Vec<(String, i64, i64)>> {
        sqlx::query_as(
            "SELECT verdict, count(*) FILTER (WHERE outcome = 'clear'), count(*) FILTER (WHERE outcome = 'violation')
             FROM reports WHERE outcome IS NOT NULL AND verdict IS NOT NULL GROUP BY verdict ORDER BY verdict",
        )
        .fetch_all(&self.pool)
        .await
    }
}
