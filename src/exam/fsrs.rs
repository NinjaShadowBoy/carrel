//! Pure-Rust FSRS-5 spaced-repetition scheduler (0 external crates).
//!
//! Uses the standard 19 default FSRS-5 weights, power-law forgetting curve
//! `R(t, S) = (1 + (19/81) * t / S)^(-0.5)`, Leitner box backward-compatible
//! migration, and `exam_date`-aware interval capping.

use serde_json::Value;

/// Standard FSRS-5 default weights (`w[0..19]`).
pub const W: [f64; 19] = [
    0.40255, 1.18385, 3.173, 15.69105, // S0(Again..Easy)
    7.1949, 0.5345, 1.4604, 0.0046, // D0 & difficulty update
    1.54575, 0.1192, 1.01925, // recall stability
    1.9395, 0.11, 0.29605, 2.2698, // forget/lapse stability
    0.2315, 2.9898, // hard penalty & easy bonus
    0.51655, 0.6621, // short-term (same-day) stability
];

/// Power-law forgetting curve exponent for FSRS-5.
pub const DECAY: f64 = -0.5;
/// Power-law forgetting curve scale factor (`0.9^(1/DECAY) - 1 = 19/81`).
pub const FACTOR: f64 = 19.0 / 81.0;

/// Default target retrievability at next review and on `exam_date`.
pub const TARGET_RETENTION: f64 = 0.90;

/// Legacy Leitner box intervals in days, kept for migration and UI compatibility.
pub const LEGACY_BOX_INTERVALS: [i64; 6] = [1, 2, 5, 12, 30, 60];

/// FSRS-5 review rating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Rating {
    Again = 1,
    Hard = 2,
    Good = 3,
    Easy = 4,
}

/// Result of scheduling one review step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReviewResult {
    pub stability: f64,
    pub difficulty: f64,
    pub reps: u32,
    pub interval: i64,
    pub box_index: i64,
}

/// Extract numeric confidence (`1`=guess, `2`=unsure, `3`=sure) from either
/// Carrel's string labels or integer/float values.
pub fn parse_confidence(value: &Value) -> i64 {
    if let Some(s) = value.as_str() {
        match s.trim().to_ascii_lowercase().as_str() {
            "sure" | "high" | "confident" => 3,
            "unsure" | "medium" | "maybe" => 2,
            "guess" | "low" => 1,
            _ => s.trim().parse::<i64>().unwrap_or(0),
        }
    } else if let Some(n) = value.as_i64() {
        n
    } else if let Some(f) = value.as_f64() {
        f as i64
    } else {
        0
    }
}

/// Map an exam item score ratio (`award`, typically in `0.0..=1.0`) and
/// confidence (`>= 3` for sure/high) to an FSRS-5 rating.
pub fn rating_from_exam(award: f64, confidence: i64) -> Rating {
    if award <= 0.0 {
        Rating::Again
    } else if award < 1.0 {
        Rating::Hard
    } else if confidence >= 3 {
        Rating::Easy
    } else {
        Rating::Good
    }
}

/// Initial stability `S0(G)` in days for the first review.
pub fn init_stability(rating: Rating) -> f64 {
    W[(rating as usize) - 1].max(0.1)
}

/// Initial difficulty `D0(G)` clamped to `[1.0, 10.0]`.
pub fn init_difficulty(rating: Rating) -> f64 {
    let g = rating as u8 as f64;
    (W[4] - (W[5] * (g - 1.0)).exp() + 1.0).clamp(1.0, 10.0)
}

/// Power-law retrievability `R(t, S) = (1 + (19/81) * t / S)^(-0.5)`.
pub fn retrievability(elapsed_days: f64, stability: f64) -> f64 {
    if stability <= 0.0 {
        return 0.0;
    }
    let t = elapsed_days.max(0.0);
    (1.0 + FACTOR * t / stability).powf(DECAY)
}

/// Optimal interval in whole days (>= 1) for a target retention `r`.
pub fn interval_days(stability: f64, target_retention: f64) -> i64 {
    let r = target_retention.clamp(0.5, 0.99);
    let s = stability.max(0.1);
    let raw = (s / FACTOR) * (r.powf(1.0 / DECAY) - 1.0);
    raw.round().max(1.0) as i64
}

/// FSRS-5 mean-reverting difficulty update clamped to `[1.0, 10.0]`.
pub fn next_difficulty(difficulty: f64, rating: Rating) -> f64 {
    let g = rating as u8 as f64;
    let delta_d = -W[6] * (g - 3.0);
    let damped = difficulty + delta_d * (10.0 - difficulty) / 9.0;
    let d0_easy = init_difficulty(Rating::Easy);
    (W[7] * d0_easy + (1.0 - W[7]) * damped).clamp(1.0, 10.0)
}

/// FSRS-5 short-term (same-day) stability update.
pub fn short_term_stability(stability: f64, rating: Rating) -> f64 {
    let g = rating as u8 as f64;
    (stability * (W[17] * (g - 3.0 + W[18])).exp()).max(0.1)
}

/// FSRS-5 stability update after a successful recall (`Hard`, `Good`, or `Easy`).
pub fn next_recall_stability(
    difficulty: f64,
    stability: f64,
    retrievability_val: f64,
    rating: Rating,
) -> f64 {
    let hard_penalty = if rating == Rating::Hard { W[15] } else { 1.0 };
    let easy_bonus = if rating == Rating::Easy { W[16] } else { 1.0 };
    let factor = W[8].exp()
        * (11.0 - difficulty)
        * stability.powf(-W[9])
        * (((1.0 - retrievability_val) * W[10]).exp() - 1.0)
        * hard_penalty
        * easy_bonus;
    (stability * (1.0 + factor)).max(0.1)
}

/// FSRS-5 stability update after a lapse/forget (`Again`).
pub fn next_forget_stability(difficulty: f64, stability: f64, retrievability_val: f64) -> f64 {
    let decayed = W[11]
        * difficulty.powf(-W[12])
        * ((stability + 1.0).powf(W[13]) - 1.0)
        * ((1.0 - retrievability_val) * W[14]).exp();
    decayed.clamp(0.1, stability.max(0.1))
}

/// Derive a Leitner-compatible box index (`0..=5`) from stability in days.
pub fn box_from_stability(stability: f64) -> i64 {
    if stability >= LEGACY_BOX_INTERVALS[5] as f64 {
        5
    } else if stability >= LEGACY_BOX_INTERVALS[4] as f64 {
        4
    } else if stability >= LEGACY_BOX_INTERVALS[3] as f64 {
        3
    } else if stability >= LEGACY_BOX_INTERVALS[2] as f64 {
        2
    } else if stability >= LEGACY_BOX_INTERVALS[1] as f64 {
        1
    } else {
        0
    }
}

/// Initialize `(stability, difficulty)` from a legacy Leitner box index (`0..=5`).
pub fn migrate_from_box(box_index: i64) -> (f64, f64) {
    let idx = box_index.clamp(0, (LEGACY_BOX_INTERVALS.len() - 1) as i64) as usize;
    (
        LEGACY_BOX_INTERVALS[idx] as f64,
        init_difficulty(Rating::Good),
    )
}

/// Cap a scheduled review interval so an upcoming `exam_date` never falls
/// before the next review and retrievability on `exam_date` stays `>= target_retention`.
pub fn cap_interval_for_exam_date(
    review_day: i64,
    interval: i64,
    stability: f64,
    exam_day: Option<i64>,
    target_retention: f64,
) -> i64 {
    let mut capped = interval.max(1);
    let Some(exam_day) = exam_day else {
        return capped;
    };
    let days_to_exam = exam_day - review_day;
    if days_to_exam <= 0 {
        return capped;
    }
    let max_before_exam = if days_to_exam > 1 {
        days_to_exam - 1
    } else {
        days_to_exam
    };
    if capped > max_before_exam {
        capped = max_before_exam.max(1);
    }
    while capped > 1 && retrievability(capped as f64, stability) < target_retention {
        capped -= 1;
    }
    capped
}

/// Run one FSRS-5 review step given current memory state and elapsed days.
///
/// When `reps == 0` and `stability <= 0.0`, this initializes `(S0, D0)` from `rating`.
/// If `exam_day` is provided and in the future, the returned interval is capped so
/// retrievability meets `TARGET_RETENTION` on or before `exam_day`.
pub fn review(
    stability: f64,
    difficulty: f64,
    reps: u32,
    elapsed_days: f64,
    rating: Rating,
    review_day: i64,
    exam_day: Option<i64>,
) -> ReviewResult {
    let (next_s, next_d) = if reps == 0 && stability <= 0.0 {
        (init_stability(rating), init_difficulty(rating))
    } else {
        let s = stability.max(0.1);
        let d = if difficulty > 0.0 {
            difficulty.clamp(1.0, 10.0)
        } else {
            init_difficulty(Rating::Good)
        };
        let next_d = next_difficulty(d, rating);
        let next_s = if elapsed_days < 1.0 {
            short_term_stability(s, rating)
        } else {
            let r = retrievability(elapsed_days, s);
            match rating {
                Rating::Again => next_forget_stability(d, s, r),
                Rating::Hard | Rating::Good | Rating::Easy => {
                    next_recall_stability(d, s, r, rating)
                }
            }
        };
        (next_s, next_d)
    };
    let raw_interval = interval_days(next_s, TARGET_RETENTION);
    let interval =
        cap_interval_for_exam_date(review_day, raw_interval, next_s, exam_day, TARGET_RETENTION);
    ReviewResult {
        stability: (next_s * 1000.0).round() / 1000.0,
        difficulty: (next_d * 1000.0).round() / 1000.0,
        reps: reps + 1,
        interval,
        box_index: box_from_stability(next_s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_law_retrievability_matches_target_at_stability() {
        let r = retrievability(10.0, 10.0);
        assert!((r - 0.90).abs() < 1e-12, "expected 0.90, got {r}");
        assert!((retrievability(0.0, 10.0) - 1.0).abs() < 1e-12);
        assert!(retrievability(20.0, 10.0) < 0.90);
        assert_eq!(retrievability(5.0, 0.0), 0.0);
    }

    #[test]
    fn rating_mapping_from_exam_results() {
        assert_eq!(rating_from_exam(0.0, 3), Rating::Again);
        assert_eq!(rating_from_exam(0.0, 1), Rating::Again);
        assert_eq!(rating_from_exam(0.5, 3), Rating::Hard);
        assert_eq!(rating_from_exam(0.99, 2), Rating::Hard);
        assert_eq!(rating_from_exam(1.0, 0), Rating::Good);
        assert_eq!(rating_from_exam(1.0, 2), Rating::Good);
        assert_eq!(rating_from_exam(1.0, 3), Rating::Easy);
        assert_eq!(parse_confidence(&serde_json::json!("sure")), 3);
        assert_eq!(parse_confidence(&serde_json::json!("unsure")), 2);
        assert_eq!(parse_confidence(&serde_json::json!("guess")), 1);
        assert_eq!(parse_confidence(&serde_json::json!(3)), 3);
    }

    #[test]
    fn recall_grows_stability_and_lapse_decays_it() {
        let first = review(0.0, 0.0, 0, 0.0, Rating::Good, 0, None);
        assert!((first.stability - W[2]).abs() < 1e-3);
        assert!(first.difficulty >= 1.0 && first.difficulty <= 10.0);
        assert_eq!(first.reps, 1);

        let second = review(
            first.stability,
            first.difficulty,
            first.reps,
            first.interval as f64,
            Rating::Good,
            first.interval,
            None,
        );
        assert!(
            second.stability > first.stability,
            "recall must grow stability: {} -> {}",
            first.stability,
            second.stability
        );
        assert!(second.interval >= first.interval);

        let lapsed = review(
            second.stability,
            second.difficulty,
            second.reps,
            second.interval as f64,
            Rating::Again,
            first.interval + second.interval,
            None,
        );
        assert!(
            lapsed.stability < second.stability,
            "lapse must decay stability: {} -> {}",
            second.stability,
            lapsed.stability
        );
        assert!(lapsed.difficulty >= second.difficulty);
    }

    #[test]
    fn difficulty_stays_clamped_within_bounds() {
        let mut d = init_difficulty(Rating::Again);
        for _ in 0..50 {
            d = next_difficulty(d, Rating::Again);
            assert!((1.0..=10.0).contains(&d), "out of bounds: {d}");
        }
        for _ in 0..50 {
            d = next_difficulty(d, Rating::Easy);
            assert!((1.0..=10.0).contains(&d), "out of bounds: {d}");
        }
    }

    #[test]
    fn exam_date_caps_interval_for_target_retention() {
        // Without exam_date: 30-day stability schedules 30 days out.
        let free = cap_interval_for_exam_date(0, 30, 30.0, None, TARGET_RETENTION);
        assert_eq!(free, 30);

        // With exam_date 10 days away: pulls review before exam day.
        let capped = cap_interval_for_exam_date(0, 30, 30.0, Some(10), TARGET_RETENTION);
        assert_eq!(capped, 9);
        assert!(retrievability(capped as f64, 30.0) >= TARGET_RETENTION);

        // With exam_date 1 day away: schedules tomorrow.
        let tomorrow = cap_interval_for_exam_date(0, 12, 12.0, Some(1), TARGET_RETENTION);
        assert_eq!(tomorrow, 1);

        // With low stability and exam_date far away: guarantees R >= 0.90 at capped interval.
        let low_s = cap_interval_for_exam_date(0, 15, 5.0, Some(20), TARGET_RETENTION);
        assert!(low_s <= 5);
        assert!(retrievability(low_s as f64, 5.0) >= TARGET_RETENTION);
    }

    #[test]
    fn legacy_box_migration_and_box_compat() {
        for (b, expected_s) in LEGACY_BOX_INTERVALS.iter().enumerate() {
            let (s, d) = migrate_from_box(b as i64);
            assert_eq!(s, *expected_s as f64);
            assert!((1.0..=10.0).contains(&d));
            assert_eq!(box_from_stability(s), b as i64);
        }
        assert_eq!(box_from_stability(0.4), 0);
        assert_eq!(box_from_stability(120.0), 5);
    }
}
