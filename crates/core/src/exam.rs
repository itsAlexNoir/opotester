//! An official exam ready to be stored: questions in booklet order with their key status.

use crate::profile::ExamProfile;
use crate::question::QuestionDraft;

#[derive(Debug, Clone, PartialEq)]
pub struct ExamItemInput {
    /// Number printed in the booklet.
    pub number: u32,
    pub draft: QuestionDraft,
    pub reserve: bool,
    pub annulled: bool,
    pub section_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExamInput {
    pub id: String,
    pub name: String,
    pub year: Option<i32>,
    /// The rules of this exam as published.
    pub profile: ExamProfile,
    pub source: String,
    pub items: Vec<ExamItemInput>,
}
