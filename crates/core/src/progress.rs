//! Progress over time: trend of mock exams, the weak-block alert, heat map and coverage.
//! Everything works on plain records so it can be tested without a database.

use std::collections::BTreeMap;

use crate::analysis::{BlockStat, Tally, by_block};
use crate::scoring::Outcome;
use crate::syllabus::Syllabus;

/// One answered question (blank answers are recorded too, for exams).
#[derive(Debug, Clone, PartialEq)]
pub struct AnswerRecord {
    pub session_id: i64,
    pub at_ms: i64,
    /// Topic numbers in the syllabus being viewed.
    pub topics: Vec<u32>,
    pub outcome: Outcome,
}

/// Share of the exam's available points a result represents, 0..=100 (never negative).
pub fn net_percent(correct: u32, wrong: u32, questions: u32, penalty: f64) -> f64 {
    if questions == 0 {
        return 0.0;
    }
    ((f64::from(correct) - f64::from(wrong) * penalty) / f64::from(questions) * 100.0).max(0.0)
}

/// Target the guide recommends reaching in mocks.
pub const GUIDE_TARGET_PCT: f64 = 65.0;

#[derive(Debug, Clone, PartialEq)]
pub struct BlockAlert {
    pub block: u32,
    pub title: String,
    /// Accuracy (0..=1) in each of the mocks that triggered the alert, oldest first.
    pub accuracies: Vec<f64>,
}

/// Block accuracy per mock, oldest mock first.
pub fn blocks_per_mock(syllabus: &Syllabus, records: &[AnswerRecord], mock_sessions: &[i64]) -> Vec<(i64, Vec<BlockStat>)> {
    mock_sessions
        .iter()
        .map(|id| {
            let items: Vec<(Vec<u32>, Outcome)> = records.iter().filter(|r| r.session_id == *id).map(|r| (r.topics.clone(), r.outcome)).collect();
            (*id, by_block(syllabus, &items))
        })
        .collect()
}

/// The guide's rule: a block under `threshold` in each of its last `streak` mocks.
///
/// Only mocks that asked at least `min_questions` of the block count as an appearance, so a
/// single unlucky question does not raise an alarm; a mock that did not cover the block neither
/// confirms nor breaks the streak.
pub fn weak_block_alerts(per_mock: &[Vec<BlockStat>], threshold: f64, streak: usize, min_questions: u32) -> Vec<BlockAlert> {
    let mut appearances: BTreeMap<u32, (String, Vec<f64>)> = BTreeMap::new();
    for mock in per_mock {
        for b in mock.iter().filter(|b| b.tally.total() >= min_questions) {
            appearances.entry(b.number).or_insert_with(|| (b.title.clone(), vec![])).1.push(b.tally.accuracy());
        }
    }
    appearances
        .into_iter()
        .filter(|(_, (_, acc))| acc.len() >= streak && acc[acc.len() - streak..].iter().all(|a| *a < threshold))
        .map(|(block, (title, acc))| BlockAlert { block, title, accuracies: acc[acc.len() - streak..].to_vec() })
        .collect()
}

const WEEK_MS: i64 = 7 * 86_400_000;

#[derive(Debug, Clone, PartialEq)]
pub struct HeatRow {
    pub block: u32,
    pub title: String,
    /// Oldest week first; `None` when nothing was answered that week.
    pub weeks: Vec<Option<Tally>>,
}

/// Blocks × weeks, for the last `weeks` weeks ending at `now_ms`. Only answered questions count.
pub fn weekly_heatmap(syllabus: &Syllabus, records: &[AnswerRecord], weeks: usize, now_ms: i64) -> Vec<HeatRow> {
    let mut rows: Vec<HeatRow> = syllabus.blocks.iter().map(|b| HeatRow { block: b.number, title: b.title.clone(), weeks: vec![None; weeks] }).collect();
    for r in records.iter().filter(|r| r.outcome != Outcome::Blank) {
        let age = ((now_ms - r.at_ms).max(0) / WEEK_MS) as usize;
        if age >= weeks {
            continue;
        }
        let Some(block) = r.topics.iter().find_map(|t| syllabus.block_of(*t)) else { continue };
        if let Some(row) = rows.iter_mut().find(|row| row.block == block.number) {
            row.weeks[weeks - 1 - age].get_or_insert_with(Tally::default).add(r.outcome);
        }
    }
    rows.retain(|row| row.weeks.iter().any(Option::is_some));
    rows
}

#[derive(Debug, Clone, PartialEq)]
pub struct TopicCoverage {
    pub number: u32,
    pub title: String,
    pub block: u32,
    /// Questions available in the bank for this topic.
    pub in_bank: u32,
    pub tally: Tally,
    pub last_seen_ms: Option<i64>,
}

/// One row per topic: bank size, personal record, and when it was last practised.
pub fn coverage(syllabus: &Syllabus, bank_counts: &std::collections::HashMap<u32, u32>, records: &[AnswerRecord]) -> Vec<TopicCoverage> {
    let mut tallies: BTreeMap<u32, (Tally, i64)> = BTreeMap::new();
    for r in records.iter().filter(|r| r.outcome != Outcome::Blank) {
        if let Some(t) = r.topics.iter().find(|t| syllabus.topic(**t).is_some()) {
            let e = tallies.entry(*t).or_insert((Tally::default(), i64::MIN));
            e.0.add(r.outcome);
            e.1 = e.1.max(r.at_ms);
        }
    }
    syllabus
        .blocks
        .iter()
        .flat_map(|b| b.topics.iter().map(move |t| (b.number, t)))
        .map(|(block, t)| {
            let (tally, last) = tallies.get(&t.number).copied().unwrap_or((Tally::default(), i64::MIN));
            TopicCoverage {
                number: t.number,
                title: t.title.clone(),
                block,
                in_bank: bank_counts.get(&t.number).copied().unwrap_or(0),
                tally,
                last_seen_ms: (last != i64::MIN).then_some(last),
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Readiness {
    pub topics: u32,
    pub with_questions: u32,
    pub practised: u32,
    /// Topics practised with at least `min_answers` answers and `good_accuracy` or better.
    pub solid: u32,
    /// Accuracy over all answered questions, if any.
    pub accuracy: Option<f64>,
}

pub fn readiness(cov: &[TopicCoverage], min_answers: u32, good_accuracy: f64) -> Readiness {
    let answered: u32 = cov.iter().map(|c| c.tally.total()).sum();
    let right: u32 = cov.iter().map(|c| c.tally.correct).sum();
    Readiness {
        topics: cov.len() as u32,
        with_questions: cov.iter().filter(|c| c.in_bank > 0).count() as u32,
        practised: cov.iter().filter(|c| c.tally.total() > 0).count() as u32,
        solid: cov.iter().filter(|c| c.tally.total() >= min_answers && c.tally.accuracy() >= good_accuracy).count() as u32,
        accuracy: (answered > 0).then(|| f64::from(right) / f64::from(answered)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin;
    use Outcome::*;

    fn tec() -> Syllabus {
        builtin::syllabi().unwrap().into_iter().find(|s| s.id == "tec-d3").unwrap()
    }

    fn rec(session: i64, at: i64, topic: u32, o: Outcome) -> AnswerRecord {
        AnswerRecord { session_id: session, at_ms: at, topics: vec![topic], outcome: o }
    }

    #[test]
    fn net_percent_applies_the_penalty_and_never_goes_negative() {
        assert!((net_percent(64, 18, 100, 1.0 / 3.0) - 58.0).abs() < 1e-9);
        assert_eq!(net_percent(1, 9, 10, 1.0 / 3.0), 0.0);
        assert_eq!(net_percent(0, 0, 0, 0.25), 0.0);
    }

    fn block_stat(number: u32, correct: u32, wrong: u32) -> BlockStat {
        BlockStat { number, title: format!("B{number}"), tally: Tally { correct, wrong, blank: 0 } }
    }

    #[test]
    fn the_alert_needs_the_same_block_under_the_line_in_consecutive_mocks() {
        let mocks = vec![
            vec![block_stat(8, 1, 5), block_stat(2, 5, 1)],
            vec![block_stat(8, 2, 4), block_stat(2, 2, 4)],
        ];
        let alerts = weak_block_alerts(&mocks, 0.5, 2, 3);
        assert_eq!(alerts.iter().map(|a| a.block).collect::<Vec<_>>(), vec![8], "block 2 recovered then dropped: only one bad mock");
        assert_eq!(alerts[0].accuracies.len(), 2);
        assert!(alerts[0].accuracies.iter().all(|a| *a < 0.5));
    }

    #[test]
    fn a_good_mock_in_between_clears_the_alert_and_small_samples_are_ignored() {
        let bad = |n| vec![block_stat(n, 1, 5)];
        let good = |n| vec![block_stat(n, 5, 1)];
        assert!(weak_block_alerts(&[bad(8), good(8)], 0.5, 2, 3).is_empty());
        assert!(weak_block_alerts(&[bad(8), good(8), bad(8)], 0.5, 2, 3).is_empty(), "bad, good, bad is not two in a row");
        assert_eq!(weak_block_alerts(&[good(8), bad(8), bad(8)], 0.5, 2, 3).len(), 1);
        let tiny = vec![vec![block_stat(8, 0, 2)], vec![block_stat(8, 0, 2)]];
        assert!(weak_block_alerts(&tiny, 0.5, 2, 3).is_empty(), "two questions are not evidence");
        // A mock that does not ask about the block does not break the streak.
        let gap = vec![bad(8), vec![block_stat(1, 5, 0)], bad(8)];
        assert_eq!(weak_block_alerts(&gap, 0.5, 2, 3).len(), 1);
        assert!(weak_block_alerts(&[bad(8)], 0.5, 2, 3).is_empty(), "one mock is not a streak");
    }

    #[test]
    fn blocks_are_computed_per_mock_in_the_order_given() {
        let s = tec();
        let (t1, t2) = (s.blocks[0].topics[0].number, s.blocks[1].topics[0].number);
        let records = vec![rec(1, 0, t1, Correct), rec(1, 0, t2, Wrong), rec(2, 0, t2, Wrong), rec(9, 0, t1, Correct)];
        let per = blocks_per_mock(&s, &records, &[2, 1]);
        assert_eq!(per[0].0, 2);
        assert_eq!(per[0].1.len(), 1);
        assert_eq!(per[1].1.len(), 2);
    }

    #[test]
    fn heatmap_places_answers_in_their_week_and_skips_blanks_and_old_ones() {
        let s = tec();
        let t = s.blocks[0].topics[0].number;
        let now = 100 * WEEK_MS;
        let records = vec![
            rec(1, now - 1000, t, Correct),                 // this week
            rec(1, now - 1000, t, Wrong),                   // this week
            rec(2, now - WEEK_MS - 10, t, Correct),         // last week
            rec(3, now - 10 * WEEK_MS, t, Correct),         // too old for 4 weeks
            rec(4, now - 1000, t, Blank),                   // not answered
        ];
        let rows = weekly_heatmap(&s, &records, 4, now);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].weeks[3], Some(Tally { correct: 1, wrong: 1, blank: 0 }));
        assert_eq!(rows[0].weeks[2], Some(Tally { correct: 1, wrong: 0, blank: 0 }));
        assert_eq!(rows[0].weeks[0], None);
    }

    #[test]
    fn coverage_and_readiness_summarise_practice() {
        let s = tec();
        let (a, b) = (s.blocks[0].topics[0].number, s.blocks[0].topics[1].number);
        let counts = [(a, 10u32), (b, 5)].into_iter().collect();
        let mut records = vec![];
        for i in 0..5 {
            records.push(rec(1, 1000 + i, a, if i < 4 { Correct } else { Wrong }));
        }
        records.push(rec(1, 9999, b, Wrong));
        let cov = coverage(&s, &counts, &records);
        assert_eq!(cov.len(), s.topic_count());
        let ca = cov.iter().find(|c| c.number == a).unwrap();
        assert_eq!((ca.in_bank, ca.tally.total(), ca.last_seen_ms), (10, 5, Some(1004)));
        let cb = cov.iter().find(|c| c.number == b).unwrap();
        assert_eq!(cb.last_seen_ms, Some(9999));
        assert!(cov.iter().any(|c| c.last_seen_ms.is_none()), "untouched topics have no date");
        let r = readiness(&cov, 5, 0.7);
        assert_eq!((r.with_questions, r.practised, r.solid), (2, 2, 1));
        assert!((r.accuracy.unwrap() - 4.0 / 6.0).abs() < 1e-9);
    }
}
