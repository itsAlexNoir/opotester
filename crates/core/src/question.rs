//! A question as it comes out of an importer and goes into the database.

use serde::{Deserialize, Serialize};

/// A topic of a given syllabus, e.g. `tec-d3` topic 12.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TopicRef {
    pub syllabus: String,
    pub number: u32,
}

impl TopicRef {
    pub fn new(syllabus: impl Into<String>, number: u32) -> Self {
        Self { syllabus: syllabus.into(), number }
    }
}

/// A complete, valid question: at least two options and exactly one correct.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionDraft {
    /// Number in the file it came from (for messages only; not stored).
    pub number: u32,
    /// Markdown, may contain `$…$` math.
    pub stem: String,
    pub options: Vec<String>,
    /// Index into `options`.
    pub correct: usize,
    pub explanation: Option<String>,
    pub reference: Option<String>,
    /// `own:<file>`, `official:2026`, `import:<file>`…
    pub source: String,
    pub topics: Vec<TopicRef>,
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl QuestionDraft {
    /// Identity of the question: hash of the stem and the options in order, ignoring whitespace.
    ///
    /// The correct answer, explanation and topics are deliberately **not** part of it, so fixing
    /// a wrong key and re-importing updates the question instead of creating a duplicate.
    pub fn hash(&self) -> String {
        let mut hasher = blake3::Hasher::new();
        hasher.update(normalize(&self.stem).as_bytes());
        for option in &self.options {
            hasher.update(b"\x1f");
            hasher.update(normalize(option).as_bytes());
        }
        hasher.finalize().to_hex().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> QuestionDraft {
        QuestionDraft {
            number: 1,
            stem: "¿Qué es  FAIR?".into(),
            options: vec!["a".into(), "b".into()],
            correct: 0,
            explanation: None,
            reference: None,
            source: "own:x".into(),
            topics: vec![],
        }
    }

    #[test]
    fn hash_ignores_whitespace_key_and_explanation() {
        let a = draft();
        let mut b = draft();
        b.stem = "  ¿Qué es FAIR?\n".into();
        b.correct = 1;
        b.explanation = Some("x".into());
        b.number = 99;
        assert_eq!(a.hash(), b.hash());
    }

    #[test]
    fn hash_depends_on_stem_options_and_their_order() {
        let a = draft();
        let mut stem = draft();
        stem.stem.push('!');
        let mut order = draft();
        order.options.reverse();
        let mut split = draft();
        split.options = vec!["ab".into()]; // no collision between ["a","b"] and ["ab"]
        for other in [stem, order, split] {
            assert_ne!(a.hash(), other.hash());
        }
    }
}
