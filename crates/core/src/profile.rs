//! Exam profile: every rule that distinguishes one exam from another is data, not code.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::fraction::Fraction;
use crate::syllabus::Syllabus;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicRange {
    pub from: u32,
    pub to: u32,
}

impl TopicRange {
    pub fn contains(self, topic: u32) -> bool {
        (self.from..=self.to).contains(&topic)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoringRules {
    /// Maximum score of the whole test (20 for Tecnólogos, 50 for TSE).
    pub max_score: f64,
    /// Share of one correct answer lost per wrong answer, e.g. `"1/3"`.
    pub penalty_per_wrong: Fraction,
    /// Minimum total score to pass.
    pub pass_min: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    pub name: String,
    /// Number of scored questions in this section.
    pub questions: u32,
    /// Reserve questions, used in order to replace annulled ones.
    #[serde(default)]
    pub reserve: u32,
    /// Topics this section draws from; `None` means the whole syllabus.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topics: Option<TopicRange>,
    /// Minimum score this section must reach on its own, in points of the overall scale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_score: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExamProfile {
    pub id: String,
    pub name: String,
    /// Id of the syllabus this exam is about.
    pub syllabus: String,
    #[serde(default = "default_options")]
    pub options_per_question: u8,
    pub scoring: ScoringRules,
    pub sections: Vec<Section>,
    #[serde(default)]
    pub time_limit_min: Option<u32>,
    #[serde(default)]
    pub source: Option<String>,
    /// Fields whose value is assumed, not confirmed by an official document.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verify: Vec<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

fn default_options() -> u8 {
    4
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ProfileError {
    #[error("perfil no válido (JSON): {0}")]
    Json(String),
    #[error("perfil «{0}»: {1}")]
    Invalid(String, String),
}

impl ExamProfile {
    pub fn from_json(text: &str) -> Result<Self, ProfileError> {
        let p: ExamProfile = serde_json::from_str(text).map_err(|e| ProfileError::Json(e.to_string()))?;
        p.validate()?;
        Ok(p)
    }

    /// Number of scored questions over all sections.
    pub fn total_questions(&self) -> u32 {
        self.sections.iter().map(|s| s.questions).sum()
    }

    pub fn total_reserve(&self) -> u32 {
        self.sections.iter().map(|s| s.reserve).sum()
    }

    /// Points one correct answer is worth (all questions have the same value).
    /// The same exam reduced to `n` questions in a single section. The score stays on the exam's
    /// own scale (7 right out of 10 reads as «/20», not «/2»), so a partial test says what the
    /// same performance would be worth in the real exam. Section minimums do not apply.
    pub fn scaled(&self, n: u32) -> ExamProfile {
        ExamProfile {
            sections: vec![Section { id: "all".into(), name: "Test".into(), questions: n, reserve: 0, topics: None, min_score: None }],
            time_limit_min: None,
            ..self.clone()
        }
    }

    pub fn points_per_question(&self) -> f64 {
        self.scoring.max_score / f64::from(self.total_questions())
    }

    pub fn section(&self, id: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.id == id)
    }

    /// Maximum points a section can give.
    pub fn section_max(&self, section: &Section) -> f64 {
        f64::from(section.questions) * self.points_per_question()
    }

    /// Whether a field is flagged as assumed rather than confirmed.
    pub fn needs_verification(&self, field: &str) -> bool {
        self.verify.iter().any(|f| f == field)
    }

    pub fn validate(&self) -> Result<(), ProfileError> {
        let bad = |msg: String| Err(ProfileError::Invalid(self.id.clone(), msg));
        if self.id.trim().is_empty() {
            return bad("el identificador está vacío".into());
        }
        if self.options_per_question < 2 {
            return bad("necesita al menos 2 alternativas por pregunta".into());
        }
        if !(self.scoring.max_score.is_finite() && self.scoring.max_score > 0.0) {
            return bad("la puntuación máxima debe ser un número mayor que 0".into());
        }
        if !(0.0..=self.scoring.max_score).contains(&self.scoring.pass_min) {
            return bad("el mínimo para aprobar debe estar entre 0 y la puntuación máxima".into());
        }
        if self.scoring.penalty_per_wrong.to_f64() > 1.0 {
            return bad("la penalización por error no puede superar el valor de un acierto".into());
        }
        if self.sections.is_empty() {
            return bad("necesita al menos una sección".into());
        }
        let mut ids = HashSet::new();
        for s in &self.sections {
            if !ids.insert(s.id.as_str()) {
                return bad(format!("la sección «{}» está repetida", s.id));
            }
            if s.questions == 0 {
                return bad(format!("la sección «{}» no tiene preguntas", s.id));
            }
            if let Some(r) = s.topics {
                if r.from == 0 || r.from > r.to {
                    return bad(format!("el rango de temas de «{}» no es válido", s.id));
                }
            }
            if let Some(min) = s.min_score {
                if !(0.0..=self.section_max(s)).contains(&min) {
                    return bad(format!("el mínimo de «{}» no se puede alcanzar con sus preguntas", s.id));
                }
            }
        }
        if self.time_limit_min == Some(0) {
            return bad("el límite de tiempo no puede ser 0 minutos".into());
        }
        Ok(())
    }

    /// Checks that the profile points at an existing syllabus and that every topic range fits it.
    pub fn validate_against(&self, syllabus: &Syllabus) -> Result<(), ProfileError> {
        let bad = |msg: String| Err(ProfileError::Invalid(self.id.clone(), msg));
        if self.syllabus != syllabus.id {
            return bad(format!("apunta al temario «{}», no a «{}»", self.syllabus, syllabus.id));
        }
        let max = syllabus.topic_count() as u32;
        for s in &self.sections {
            if let Some(r) = s.topics {
                if r.to > max {
                    return bad(format!(
                        "la sección «{}» llega al tema {} pero el temario solo tiene {max}",
                        s.id, r.to
                    ));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid() -> ExamProfile {
        ExamProfile::from_json(
            r#"{ "id":"x","name":"x","syllabus":"s",
                 "scoring":{"max_score":20,"penalty_per_wrong":"1/3","pass_min":10},
                 "sections":[{"id":"all","name":"t","questions":100,"reserve":5}] }"#,
        )
        .unwrap()
    }

    #[test]
    fn defaults_and_derived_values() {
        let p = valid();
        assert_eq!(p.options_per_question, 4);
        assert_eq!(p.total_questions(), 100);
        assert_eq!(p.total_reserve(), 5);
        assert!((p.points_per_question() - 0.2).abs() < 1e-12);
        assert_eq!(p.time_limit_min, None);
    }

    #[test]
    fn rejects_invalid_rules() {
        let mut p = valid();
        p.scoring.pass_min = 21.0;
        assert!(p.validate().is_err());

        let mut p = valid();
        p.sections.clear();
        assert!(p.validate().is_err());

        let mut p = valid();
        p.sections.push(p.sections[0].clone());
        assert!(p.validate().is_err(), "duplicate section id");

        let mut p = valid();
        p.sections[0].topics = Some(TopicRange { from: 5, to: 2 });
        assert!(p.validate().is_err());

        let mut p = valid();
        p.options_per_question = 1;
        assert!(p.validate().is_err());

        let mut p = valid();
        p.time_limit_min = Some(0);
        assert!(p.validate().is_err());
    }

    #[test]
    fn rejects_unreachable_section_minimum() {
        let mut p = valid();
        p.sections[0].min_score = Some(25.0);
        assert!(p.validate().is_err());
    }

    #[test]
    fn invalid_json_reports_the_cause() {
        let err = ExamProfile::from_json("{").unwrap_err();
        assert!(matches!(err, ProfileError::Json(_)));
    }

    #[test]
    fn roundtrips_through_json() {
        let p = valid();
        let back = ExamProfile::from_json(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(p, back);
    }
}
