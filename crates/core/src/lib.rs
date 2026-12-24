//! Exam-agnostic domain logic for OpoTester: profiles, syllabi and scoring.
//!
//! This crate performs no I/O and has no UI dependency, so every rule that decides a result
//! (score, pass/fail, annulled questions) is unit- and property-tested here.

pub mod analysis;
pub mod builtin;
pub mod exam;
pub mod fraction;
pub mod mapping;
pub mod plan;
pub mod profile;
pub mod progress;
pub mod question;
pub mod review;
pub mod rng;
pub mod scoring;
pub mod suggest;
pub mod syllabus;

pub use exam::{ExamInput, ExamItemInput};
pub use fraction::Fraction;
pub use mapping::{MappingError, TopicMapping};
pub use plan::{Candidate, Mode, Plan, PlannedItem, Shortfall, Subset, TestConfig, Timer, Weighting, available, plan};
pub use profile::{ExamProfile, ProfileError, ScoringRules, Section, TopicRange};
pub use question::{QuestionDraft, TopicRef};
pub use scoring::{Failure, Item, Outcome, ScoreError, ScoreReport, SectionScore, expected_value_of_guess, score};
pub use suggest::{Suggestion, TopicSuggester};
pub use syllabus::{Block, Scope, Syllabus, SyllabusError, Topic};
