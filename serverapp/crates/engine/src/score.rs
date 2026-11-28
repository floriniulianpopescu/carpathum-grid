//! Turning evidence into a voyage verdict, a 0-100 risk score and reasons.

use domain::{EventClass, EventKind, RiskLevel, Verdict};

use crate::Rules;

#[derive(Debug, Clone, Copy)]
pub struct EventFact {
    pub kind: EventKind,
    pub class: EventClass,
}

/// What a radar check said about *this* ship.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadarFinding {
    /// A radar target was found at the reported AIS position.
    Confirmed,
    /// No target at the reported position.
    Mismatch,
    /// No pass, failed, or the ship had no AIS at acquisition time.
    NoData,
}

#[derive(Debug, Clone)]
pub struct ScoreInput<'a> {
    pub events: &'a [EventFact],
    pub radar: &'a [RadarFinding],
    pub past_violations: i64,
    pub positions_in_window: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scored {
    pub verdict: Verdict,
    pub score: i32,
    pub level: RiskLevel,
    pub explanation: Vec<String>,
}

pub fn score(input: &ScoreInput, rules: &Rules) -> Scored {
    let count = |pred: &dyn Fn(&EventFact) -> bool| input.events.iter().filter(|e| pred(e)).count() as i32;
    let suspicious_moves = count(&|e| e.class == EventClass::Suspicious && matches!(e.kind, EventKind::Jump | EventKind::Freeze));
    let dark_gaps = count(&|e| e.class == EventClass::Suspicious && e.kind == EventKind::Gap);
    let jammed = count(&|e| e.class == EventClass::Jammed);
    let inconclusive = count(&|e| e.class == EventClass::Inconclusive);
    let mismatches = input.radar.iter().filter(|r| **r == RadarFinding::Mismatch).count() as i32;
    let confirmed = input.radar.iter().filter(|r| **r == RadarFinding::Confirmed).count() as i32;

    let raw = suspicious_moves * rules.w_suspicious
        + dark_gaps * rules.w_dark_gap
        + mismatches * rules.w_radar_mismatch
        + jammed * rules.w_jammed
        + inconclusive * rules.w_inconclusive
        + input.past_violations.min(4) as i32 * rules.w_past_violation
        + if mismatches == 0 { confirmed * rules.w_radar_confirmed } else { 0 };
    let score = raw.clamp(0, 100);

    let verdict = if suspicious_moves > 0 || mismatches > 0 {
        Verdict::Suspicious
    } else if dark_gaps > 0 {
        Verdict::Dark
    } else if jammed > 0 {
        Verdict::Jammed
    } else {
        Verdict::Normal
    };

    let mut ex = Vec::new();
    match verdict {
        Verdict::Suspicious => ex.push("Likely liar: this ship's position anomalies did not affect the ships around it.".into()),
        Verdict::Dark => ex.push("The ship went dark on its own while nearby ships kept broadcasting.".into()),
        Verdict::Jammed => ex.push("Likely jamming victim: its anomalies match area-wide interference that hit nearby ships too.".into()),
        Verdict::Normal => ex.push("No significant AIS anomalies in this voyage window.".into()),
    }
    if mismatches > 0 {
        ex.push(format!("Sentinel-1 radar did not see the ship at its reported position in {mismatches} pass(es)."));
    }
    if confirmed > 0 {
        ex.push(format!("Sentinel-1 radar confirmed the reported position in {confirmed} pass(es)."));
    }
    if suspicious_moves > 0 {
        ex.push(format!("{suspicious_moves} ship-specific position jump(s) or freeze(s)."));
    }
    if dark_gaps > 0 {
        ex.push(format!("{dark_gaps} AIS gap(s) not explained by area interference."));
    }
    if jammed > 0 {
        ex.push(format!("{jammed} anomaly(ies) explained by area-wide jamming."));
    }
    if inconclusive > 0 {
        ex.push(format!("{inconclusive} anomaly(ies) could not be classified (too few ships nearby)."));
    }
    if input.past_violations > 0 {
        ex.push(format!("Past inspections found {} violation(s) on this vessel.", input.past_violations));
    }
    if input.positions_in_window == 0 {
        ex.push("No AIS positions were received for this vessel in the window.".into());
    }

    Scored { verdict, score, level: RiskLevel::from_score(score), explanation: ex }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: EventKind, class: EventClass) -> EventFact {
        EventFact { kind, class }
    }

    #[test]
    fn victim_scores_low() {
        let events = [ev(EventKind::Jump, EventClass::Jammed), ev(EventKind::Jump, EventClass::Jammed)];
        let s = score(&ScoreInput { events: &events, radar: &[RadarFinding::Confirmed], past_violations: 0, positions_in_window: 500 }, &Rules::default());
        assert_eq!(s.verdict, Verdict::Jammed);
        assert_eq!(s.level, RiskLevel::Low);
    }

    #[test]
    fn liar_with_radar_mismatch_is_critical() {
        let events = [ev(EventKind::Jump, EventClass::Suspicious)];
        let s = score(&ScoreInput { events: &events, radar: &[RadarFinding::Mismatch], past_violations: 0, positions_in_window: 500 }, &Rules::default());
        assert_eq!(s.verdict, Verdict::Suspicious);
        assert_eq!(s.level, RiskLevel::Critical);
    }

    #[test]
    fn lone_gap_is_dark() {
        let events = [ev(EventKind::Gap, EventClass::Suspicious)];
        let s = score(&ScoreInput { events: &events, radar: &[], past_violations: 0, positions_in_window: 100 }, &Rules::default());
        assert_eq!(s.verdict, Verdict::Dark);
    }
}
