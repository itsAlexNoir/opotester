//! Syllabus (temario): blocks of numbered topics, as published in the BOE.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// Common block of the whole area (TSE general block).
    General,
    /// Block specific to the speciality.
    Specific,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Topic {
    /// Official number in the BOE.
    pub number: u32,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    pub number: u32,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
    pub topics: Vec<Topic>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Syllabus {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub source: Option<String>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, thiserror::Error)]
pub enum SyllabusError {
    #[error("temario no válido (JSON): {0}")]
    Json(#[from] serde_json::Error),
    #[error("el temario «{0}» no tiene temas")]
    Empty(String),
    #[error("el tema {0} aparece más de una vez en el temario «{1}»")]
    DuplicateTopic(u32, String),
    #[error("los temas del temario «{0}» no son consecutivos desde 1 (falta el {1})")]
    Gap(String, u32),
    #[error("el título del tema {0} está vacío")]
    EmptyTitle(u32),
}

impl Syllabus {
    pub fn from_json(text: &str) -> Result<Self, SyllabusError> {
        let s: Syllabus = serde_json::from_str(text)?;
        s.validate()?;
        Ok(s)
    }

    pub fn validate(&self) -> Result<(), SyllabusError> {
        let mut seen = HashSet::new();
        for t in self.topics() {
            if t.title.trim().is_empty() {
                return Err(SyllabusError::EmptyTitle(t.number));
            }
            if !seen.insert(t.number) {
                return Err(SyllabusError::DuplicateTopic(t.number, self.id.clone()));
            }
        }
        if seen.is_empty() {
            return Err(SyllabusError::Empty(self.id.clone()));
        }
        // Numbers must run 1..=n without holes.
        if let Some(missing) = (1..=seen.len() as u32).find(|n| !seen.contains(n)) {
            return Err(SyllabusError::Gap(self.id.clone(), missing));
        }
        Ok(())
    }

    pub fn topics(&self) -> impl Iterator<Item = &Topic> {
        self.blocks.iter().flat_map(|b| b.topics.iter())
    }

    pub fn topic_count(&self) -> usize {
        self.topics().count()
    }

    pub fn topic(&self, number: u32) -> Option<&Topic> {
        self.topics().find(|t| t.number == number)
    }

    pub fn block_of(&self, topic_number: u32) -> Option<&Block> {
        self.blocks.iter().find(|b| b.topics.iter().any(|t| t.number == topic_number))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn syl(numbers: &[u32]) -> Syllabus {
        Syllabus {
            id: "t".into(),
            name: "t".into(),
            source: None,
            blocks: vec![Block {
                number: 1,
                title: "b".into(),
                scope: None,
                topics: numbers.iter().map(|&n| Topic { number: n, title: format!("tema {n}") }).collect(),
            }],
        }
    }

    #[test]
    fn accepts_consecutive_topics() {
        assert!(syl(&[1, 2, 3]).validate().is_ok());
    }

    #[test]
    fn rejects_duplicates_gaps_and_empty() {
        assert!(matches!(syl(&[1, 1]).validate(), Err(SyllabusError::DuplicateTopic(1, _))));
        assert!(matches!(syl(&[1, 3]).validate(), Err(SyllabusError::Gap(_, 2))));
        assert!(matches!(syl(&[]).validate(), Err(SyllabusError::Empty(_))));
    }

    #[test]
    fn lookup_topic_and_block() {
        let s = syl(&[1, 2]);
        assert_eq!(s.topic(2).unwrap().title, "tema 2");
        assert_eq!(s.block_of(1).unwrap().number, 1);
        assert!(s.topic(9).is_none());
    }
}
