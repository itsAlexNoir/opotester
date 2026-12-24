//! Reading a finished test: how did each block and topic go?

use std::collections::BTreeMap;

use crate::scoring::Outcome;
use crate::syllabus::Syllabus;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    pub correct: u32,
    pub wrong: u32,
    pub blank: u32,
}

impl Tally {
    pub fn add(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Correct => self.correct += 1,
            Outcome::Wrong => self.wrong += 1,
            Outcome::Blank => self.blank += 1,
        }
    }

    pub fn total(self) -> u32 {
        self.correct + self.wrong + self.blank
    }

    /// Share of correct answers among all questions (blanks count against), 0..=1.
    pub fn accuracy(self) -> f64 {
        if self.total() == 0 { 0.0 } else { f64::from(self.correct) / f64::from(self.total()) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockStat {
    pub number: u32,
    pub title: String,
    pub tally: Tally,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicStat {
    pub number: u32,
    pub title: String,
    pub tally: Tally,
}

/// A question belongs to the first of its topics that exists in the syllabus; the rest of the
/// topics it covers do not count it again.
fn home_topic(syllabus: &Syllabus, topics: &[u32]) -> Option<u32> {
    topics.iter().copied().find(|t| syllabus.topic(*t).is_some())
}

/// Per-block tallies in syllabus order, only for blocks that have at least one question.
pub fn by_block(syllabus: &Syllabus, items: &[(Vec<u32>, Outcome)]) -> Vec<BlockStat> {
    let mut tallies: BTreeMap<u32, Tally> = BTreeMap::new();
    for (topics, outcome) in items {
        if let Some(block) = home_topic(syllabus, topics).and_then(|t| syllabus.block_of(t)) {
            tallies.entry(block.number).or_default().add(*outcome);
        }
    }
    syllabus
        .blocks
        .iter()
        .filter_map(|b| tallies.get(&b.number).map(|t| BlockStat { number: b.number, title: b.title.clone(), tally: *t }))
        .collect()
}

/// Topics with at least one mistake or blank, weakest first (lowest accuracy, then most questions).
pub fn weakest_topics(syllabus: &Syllabus, items: &[(Vec<u32>, Outcome)], limit: usize) -> Vec<TopicStat> {
    let mut tallies: BTreeMap<u32, Tally> = BTreeMap::new();
    for (topics, outcome) in items {
        if let Some(t) = home_topic(syllabus, topics) {
            tallies.entry(t).or_default().add(*outcome);
        }
    }
    let mut stats: Vec<TopicStat> = tallies
        .into_iter()
        .filter(|(_, t)| t.correct < t.total())
        .filter_map(|(n, tally)| syllabus.topic(n).map(|t| TopicStat { number: n, title: t.title.clone(), tally }))
        .collect();
    stats.sort_by(|a, b| a.tally.accuracy().total_cmp(&b.tally.accuracy()).then(b.tally.total().cmp(&a.tally.total())).then(a.number.cmp(&b.number)));
    stats.truncate(limit);
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin;
    use Outcome::*;

    fn tec() -> Syllabus {
        builtin::syllabi().unwrap().into_iter().find(|s| s.id == "tec-d3").unwrap()
    }

    #[test]
    fn groups_answers_by_block_in_syllabus_order() {
        let s = tec();
        let b1 = &s.blocks[0];
        let b2 = &s.blocks[1];
        let items = vec![
            (vec![b2.topics[0].number], Wrong),
            (vec![b1.topics[0].number], Correct),
            (vec![b1.topics[1].number], Blank),
            (vec![b1.topics[0].number, b2.topics[0].number], Correct), // counted once, in its first topic's block
            (vec![999], Correct),                                      // not in this syllabus: ignored
        ];
        let blocks = by_block(&s, &items);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].number, b1.number);
        assert_eq!(blocks[0].tally, Tally { correct: 2, wrong: 0, blank: 1 });
        assert_eq!(blocks[1].tally, Tally { correct: 0, wrong: 1, blank: 0 });
        assert!((blocks[0].tally.accuracy() - 2.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn weakest_topics_skip_perfect_ones_and_sort_by_accuracy() {
        let s = tec();
        let t = |i: usize| s.blocks[0].topics[i].number;
        let items = vec![
            (vec![t(0)], Correct),
            (vec![t(0)], Correct),
            (vec![t(1)], Wrong),
            (vec![t(1)], Correct),
            (vec![t(2)], Wrong),
            (vec![t(2)], Blank),
        ];
        let weak = weakest_topics(&s, &items, 5);
        assert_eq!(weak.iter().map(|w| w.number).collect::<Vec<_>>(), vec![t(2), t(1)]);
        assert_eq!(weakest_topics(&s, &items, 1).len(), 1);
    }
}
