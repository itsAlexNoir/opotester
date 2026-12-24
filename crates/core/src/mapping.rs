//! Equivalence between topics of two syllabi (e.g. Tecnólogos topic 12 = TSE topic 30).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::syllabus::Syllabus;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    pub id: String,
    pub name: String,
    /// Topics of the `from` syllabus that cover this unit.
    pub from: Vec<u32>,
    /// Topics of the `to` syllabus that cover this unit.
    pub to: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicMapping {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub note: Option<String>,
    pub units: Vec<Unit>,
}

#[derive(Debug, thiserror::Error)]
pub enum MappingError {
    #[error("correspondencias no válidas (JSON): {0}")]
    Json(#[from] serde_json::Error),
    #[error("la unidad {unit} cita el tema {topic}, que no existe en el temario «{syllabus}»")]
    UnknownTopic { unit: String, topic: u32, syllabus: String },
    #[error("la unidad {0} no tiene temas en alguno de los dos lados")]
    EmptySide(String),
    #[error("los temarios dados ({0}, {1}) no son los de la correspondencia ({2}, {3})")]
    WrongSyllabi(String, String, String, String),
}

impl TopicMapping {
    pub fn from_json(text: &str) -> Result<Self, MappingError> {
        Ok(serde_json::from_str(text)?)
    }

    pub fn validate(&self, from: &Syllabus, to: &Syllabus) -> Result<(), MappingError> {
        if from.id != self.from || to.id != self.to {
            return Err(MappingError::WrongSyllabi(from.id.clone(), to.id.clone(), self.from.clone(), self.to.clone()));
        }
        for u in &self.units {
            if u.from.is_empty() || u.to.is_empty() {
                return Err(MappingError::EmptySide(u.id.clone()));
            }
            for (topics, syl) in [(&u.from, from), (&u.to, to)] {
                if let Some(&bad) = topics.iter().find(|&&t| syl.topic(t).is_none()) {
                    return Err(MappingError::UnknownTopic { unit: u.id.clone(), topic: bad, syllabus: syl.id.clone() });
                }
            }
        }
        Ok(())
    }

    /// Every `(from topic, to topic)` pair that shares a unit, without repeats.
    pub fn pairs(&self) -> Vec<(u32, u32)> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for u in &self.units {
            for &f in &u.from {
                for &t in &u.to {
                    if seen.insert((f, t)) {
                        out.push((f, t));
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use crate::builtin;

    #[test]
    fn the_shipped_mapping_is_consistent_with_both_syllabi() {
        let syllabi = builtin::syllabi().unwrap();
        let get = |id: &str| syllabi.iter().find(|s| s.id == id).unwrap();
        let mapping = builtin::topic_mapping().unwrap();
        mapping.validate(get("tec-d3"), get("tse-d3")).unwrap();
    }

    #[test]
    fn mapping_matches_the_comparison_document() {
        let m = builtin::topic_mapping().unwrap();
        let pairs = m.pairs();
        // Same material: hypothesis tests, and the multi-agent block against one TSE topic.
        assert!(pairs.contains(&(12, 30)));
        for tec in 29..=33 {
            assert!(pairs.contains(&(tec, 41)), "tema {tec}");
        }
        // 55 of the 60 Tecnólogos topics are covered by the common core.
        let covered: std::collections::HashSet<u32> = pairs.iter().map(|p| p.0).collect();
        assert_eq!(covered.len(), 55);
        // No repeated pairs.
        assert_eq!(pairs.len(), pairs.iter().collect::<std::collections::HashSet<_>>().len());
    }
}
