//! Victim vs liar: compare an anomaly with what happened to its neighbours.

use domain::{EventClass, EventKind, NeighbourStats};
use serde_json::Value;

use crate::Rules;

/// Decide the class of an anomaly and write a plain-language reason.
pub fn classify(kind: EventKind, details: &Value, stats: &NeighbourStats, rules: &Rules) -> (EventClass, String) {
    let what = describe(kind, details);
    let n = stats.neighbours;
    let a = stats.affected;
    let radius = stats.radius_km.round();
    let window = stats.window_min;
    let jam_high = stats.gpsjam_pct_bad.is_some_and(|p| p as f64 >= rules.gpsjam_high_pct);
    let jam_txt = match stats.gpsjam_pct_bad {
        Some(p) => format!(" GPSJam shows {:.0}% of aircraft with bad navigation in this area that day.", p * 100.0),
        None => String::new(),
    };

    if n >= rules.min_neighbours {
        let ratio = stats.ratio as f64;
        if ratio >= rules.jammed_ratio {
            return (
                EventClass::Jammed,
                format!(
                    "{what} {a} of {n} ships within {radius} km were affected within ±{window} min, \
                     so this looks like area-wide GPS jamming: the ship is a likely victim.{jam_txt}"
                ),
            );
        }
        if ratio <= rules.liar_ratio {
            let mut reason = format!(
                "{what} Only {a} of {n} ships within {radius} km were affected within ±{window} min, \
                 so the anomaly is specific to this ship, a typical sign of deliberate spoofing or switching AIS off."
            );
            if jam_high {
                reason.push_str(&format!("{jam_txt} Interference was present, so treat with some caution."));
            }
            return (EventClass::Suspicious, reason);
        }
        return (
            EventClass::Inconclusive,
            format!("{what} {a} of {n} nearby ships were affected: a mixed picture, neither clearly area jamming nor ship-specific.{jam_txt}"),
        );
    }

    // Too few neighbours to compare: fall back on interference maps.
    if jam_high {
        return (
            EventClass::Jammed,
            format!(
                "{what} Too few ships nearby to compare ({n}), but GPSJam reports strong interference here that day, \
                 so jamming is the likely cause (low confidence).{jam_txt}"
            ),
        );
    }
    (EventClass::Inconclusive, format!("{what} Only {n} other ships reported within {radius} km, too few to tell jamming from spoofing.{jam_txt}"))
}

/// One-sentence description of the anomaly itself.
pub fn describe(kind: EventKind, d: &Value) -> String {
    let f = |k: &str| d.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    match kind {
        EventKind::Jump => format!("Reported position jumped {:.0} km (implied speed {:.0} knots).", f("jump_km"), f("implied_kn")),
        EventKind::Freeze => {
            format!("Reported position froze for {:.0} min while the ship claimed to move at {:.0} knots.", f("frozen_min"), f("reported_sog"))
        }
        EventKind::Gap => {
            if d.get("open").and_then(Value::as_bool).unwrap_or(false) {
                "The ship stopped broadcasting AIS.".to_string()
            } else {
                format!("AIS went silent for {:.0} min; the ship reappeared {:.1} km away.", f("gap_min"), f("moved_km"))
            }
        }
        EventKind::RadarDark => "Sentinel-1 radar sees a vessel-sized target where no ship is broadcasting AIS.".to_string(),
        EventKind::RadarMismatch => {
            format!("Sentinel-1 radar does not see the ship at its reported position; the nearest radar target is {:.1} km away.", f("nearest_km"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn stats(n: i32, a: i32, jam: Option<f32>) -> NeighbourStats {
        NeighbourStats {
            neighbours: n,
            affected: a,
            ratio: if n > 0 { a as f32 / n as f32 } else { 0.0 },
            gpsjam_pct_bad: jam,
            radius_km: 30.0,
            window_min: 15,
        }
    }

    #[test]
    fn many_neighbours_affected_is_victim() {
        let (c, r) = classify(EventKind::Jump, &json!({"jump_km": 80, "implied_kn": 900}), &stats(12, 9, Some(0.4)), &Rules::default());
        assert_eq!(c, EventClass::Jammed);
        assert!(r.contains("9 of 12"));
    }

    #[test]
    fn lone_anomaly_is_liar() {
        let (c, _) = classify(EventKind::Jump, &json!({}), &stats(14, 0, Some(0.01)), &Rules::default());
        assert_eq!(c, EventClass::Suspicious);
    }

    #[test]
    fn few_neighbours_with_jamming_map() {
        assert_eq!(classify(EventKind::Gap, &json!({}), &stats(1, 0, Some(0.5)), &Rules::default()).0, EventClass::Jammed);
        assert_eq!(classify(EventKind::Gap, &json!({}), &stats(1, 0, None), &Rules::default()).0, EventClass::Inconclusive);
    }
}
