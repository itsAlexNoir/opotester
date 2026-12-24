//! Spaced review with Leitner boxes 1–5.
//!
//! A correct answer moves a question up one box and schedules it further away; a wrong one sends
//! it back to box 1 and due tomorrow. Blank answers are not evidence either way and change nothing.

pub const MAX_BOX: u8 = 5;
const DAY_MS: i64 = 86_400_000;
/// Days until the next review for a question that has just landed in box 1..=5.
const INTERVAL_DAYS: [i64; 5] = [1, 3, 7, 14, 30];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewState {
    pub box_no: u8,
    pub due_at: i64,
    pub streak: u32,
}

/// State after answering. `previous` is `None` for a question never reviewed before.
pub fn after_answer(previous: Option<ReviewState>, correct: bool, now_ms: i64) -> ReviewState {
    let (box_no, streak) = previous.map_or((1, 0), |p| (p.box_no.clamp(1, MAX_BOX), p.streak));
    if correct {
        let next = if previous.is_some() { (box_no + 1).min(MAX_BOX) } else { 2 };
        ReviewState { box_no: next, due_at: now_ms + INTERVAL_DAYS[usize::from(next) - 1] * DAY_MS, streak: streak + 1 }
    } else {
        ReviewState { box_no: 1, due_at: now_ms + INTERVAL_DAYS[0] * DAY_MS, streak: 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000_000_000_000;

    #[test]
    fn a_new_question_answered_right_starts_in_box_two() {
        let s = after_answer(None, true, NOW);
        assert_eq!((s.box_no, s.streak, s.due_at), (2, 1, NOW + 3 * DAY_MS));
    }

    #[test]
    fn a_new_question_answered_wrong_is_due_tomorrow_in_box_one() {
        let s = after_answer(None, false, NOW);
        assert_eq!((s.box_no, s.streak, s.due_at), (1, 0, NOW + DAY_MS));
    }

    #[test]
    fn climbing_is_capped_and_a_miss_resets() {
        let mut s = after_answer(None, true, NOW);
        for _ in 0..10 {
            s = after_answer(Some(s), true, NOW);
        }
        assert_eq!((s.box_no, s.due_at), (MAX_BOX, NOW + 30 * DAY_MS));
        assert_eq!(s.streak, 11);
        let reset = after_answer(Some(s), false, NOW);
        assert_eq!((reset.box_no, reset.streak), (1, 0));
    }

    #[test]
    fn intervals_grow_with_the_box() {
        let mut s = after_answer(None, true, 0);
        let mut last = s.due_at;
        for _ in 0..3 {
            s = after_answer(Some(s), true, 0);
            assert!(s.due_at > last);
            last = s.due_at;
        }
    }
}
