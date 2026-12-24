//! Scoring of a finished test. Pure functions over outcomes, so every rule is testable.
//!
//! Rules (all configured by the [`ExamProfile`]):
//! * every question is worth `max_score / total_questions`;
//! * a wrong answer subtracts `penalty_per_wrong` of one correct answer, a blank answer is neutral;
//! * annulled questions are replaced, in order, by the next valid reserve question;
//! * the total uses the net over all sections and cannot go below 0;
//! * to pass, the total must reach `pass_min` **and** every section its own `min_score`.

use serde::{Deserialize, Serialize};

use crate::profile::ExamProfile;

/// Slack for comparing computed scores with a minimum (floating-point noise only).
const EPS: f64 = 1e-9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Correct,
    Wrong,
    /// Left blank or never answered.
    Blank,
}

/// One question of a finished test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub section: String,
    pub outcome: Outcome,
    /// The tribunal annulled this question; it is replaced by a reserve one.
    pub annulled: bool,
}

impl Item {
    pub fn new(section: impl Into<String>, outcome: Outcome) -> Self {
        Self { section: section.into(), outcome, annulled: false }
    }

    pub fn annulled(section: impl Into<String>) -> Self {
        Self { section: section.into(), outcome: Outcome::Blank, annulled: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionScore {
    pub id: String,
    pub name: String,
    pub correct: u32,
    pub wrong: u32,
    pub blank: u32,
    /// Net correct answers (`correct − wrong × penalty`), before clamping.
    pub net: f64,
    /// Points on the overall scale (never negative).
    pub score: f64,
    pub max: f64,
    pub min_score: Option<f64>,
    /// Whether the section reaches its own minimum (always true when it has none).
    pub meets_min: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Failure {
    TotalBelowMin { score: f64, min: f64 },
    SectionBelowMin { section: String, score: f64, min: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoreReport {
    pub total: f64,
    pub max: f64,
    pub pass_min: f64,
    pub correct: u32,
    pub wrong: u32,
    pub blank: u32,
    /// Questions annulled by the tribunal in the main list.
    pub annulled: u32,
    /// How many of those were replaced by a reserve question.
    pub reserves_used: u32,
    /// Net correct answers over all sections, before clamping.
    pub net: f64,
    pub sections: Vec<SectionScore>,
    pub passed: bool,
    pub failures: Vec<Failure>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScoreError {
    #[error("la pregunta pertenece a la sección «{0}», que no existe en el perfil")]
    UnknownSection(String),
}

/// Scores a finished test.
///
/// `main` holds the scored questions, `reserve` the reserve ones in order. Annulled main
/// questions take the next non-annulled reserve question (and its section); if the reserves run
/// out they are simply dropped.
pub fn score(profile: &ExamProfile, main: &[Item], reserve: &[Item]) -> Result<ScoreReport, ScoreError> {
    for item in main.iter().chain(reserve) {
        if profile.section(&item.section).is_none() {
            return Err(ScoreError::UnknownSection(item.section.clone()));
        }
    }

    let mut spare = reserve.iter().filter(|r| !r.annulled);
    let mut annulled = 0;
    let mut reserves_used = 0;
    let mut effective: Vec<(&str, Outcome)> = Vec::with_capacity(main.len());
    for item in main {
        if item.annulled {
            annulled += 1;
            if let Some(r) = spare.next() {
                reserves_used += 1;
                // The replacement counts in the section of the question it replaces.
                effective.push((item.section.as_str(), r.outcome));
            }
        } else {
            effective.push((item.section.as_str(), item.outcome));
        }
    }

    let penalty = profile.scoring.penalty_per_wrong;
    let (num, den) = (i64::from(penalty.num()), i64::from(penalty.den()));
    let per_question = profile.points_per_question();
    // Net answers in units of 1/den, so a 1/3 penalty stays exact until the final division.
    let net_units = |correct: u32, wrong: u32| i64::from(correct) * den - i64::from(wrong) * num;
    let to_points = |units: i64| units.max(0) as f64 / den as f64 * per_question;

    let mut sections = Vec::with_capacity(profile.sections.len());
    let (mut tc, mut tw, mut tb) = (0u32, 0u32, 0u32);
    for s in &profile.sections {
        let (mut c, mut w, mut b) = (0u32, 0u32, 0u32);
        for (_, outcome) in effective.iter().filter(|(id, _)| *id == s.id) {
            match outcome {
                Outcome::Correct => c += 1,
                Outcome::Wrong => w += 1,
                Outcome::Blank => b += 1,
            }
        }
        let units = net_units(c, w);
        let points = to_points(units);
        let meets_min = s.min_score.is_none_or(|m| points + EPS >= m);
        sections.push(SectionScore {
            id: s.id.clone(),
            name: s.name.clone(),
            correct: c,
            wrong: w,
            blank: b,
            net: units as f64 / den as f64,
            score: points,
            max: profile.section_max(s),
            min_score: s.min_score,
            meets_min,
        });
        (tc, tw, tb) = (tc + c, tw + w, tb + b);
    }

    let total_units = net_units(tc, tw);
    let total = to_points(total_units);
    let mut failures = Vec::new();
    if total + EPS < profile.scoring.pass_min {
        failures.push(Failure::TotalBelowMin { score: total, min: profile.scoring.pass_min });
    }
    for s in sections.iter().filter(|s| !s.meets_min) {
        failures.push(Failure::SectionBelowMin {
            section: s.id.clone(),
            score: s.score,
            min: s.min_score.unwrap_or_default(),
        });
    }

    Ok(ScoreReport {
        total,
        max: profile.scoring.max_score,
        pass_min: profile.scoring.pass_min,
        correct: tc,
        wrong: tw,
        blank: tb,
        annulled,
        reserves_used,
        net: total_units as f64 / den as f64,
        sections,
        passed: failures.is_empty(),
        failures,
    })
}

/// Expected gain, in units of one correct answer, of guessing among `remaining` options
/// (those not ruled out) when each wrong answer costs `penalty` of a correct one.
///
/// With 4 options and a 1/3 penalty, a blind guess is worth exactly 0; ruling out one option
/// makes it positive, which is the rule "answer whenever you can discard at least one".
pub fn expected_value_of_guess(remaining: u32, penalty: crate::Fraction) -> f64 {
    if remaining == 0 {
        return 0.0;
    }
    let p = 1.0 / f64::from(remaining);
    p - (1.0 - p) * penalty.to_f64()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin;
    use proptest::prelude::*;

    fn profile(id: &str) -> ExamProfile {
        builtin::profiles().unwrap().into_iter().find(|p| p.id == id).unwrap()
    }

    fn items(section: &str, c: u32, w: u32, b: u32) -> Vec<Item> {
        let mut v = Vec::new();
        v.extend((0..c).map(|_| Item::new(section, Outcome::Correct)));
        v.extend((0..w).map(|_| Item::new(section, Outcome::Wrong)));
        v.extend((0..b).map(|_| Item::new(section, Outcome::Blank)));
        v
    }

    #[test]
    fn tecnologos_2026_boundary_is_exactly_the_pass_mark() {
        // 60 correct, 30 wrong, 10 blank: net 60 − 10 = 50 → 50 × 0.2 = 10.0 → passes.
        let r = score(&profile("tecnologos-opi-d3"), &items("all", 60, 30, 10), &[]).unwrap();
        assert!((r.total - 10.0).abs() < 1e-12, "{}", r.total);
        assert!(r.passed);
        assert_eq!((r.correct, r.wrong, r.blank), (60, 30, 10));
    }

    #[test]
    fn tecnologos_2026_one_net_answer_below_fails() {
        let r = score(&profile("tecnologos-opi-d3"), &items("all", 59, 30, 11), &[]).unwrap();
        assert!((r.total - 9.8).abs() < 1e-12);
        assert!(!r.passed);
        assert!(matches!(r.failures[0], Failure::TotalBelowMin { .. }));
    }

    #[test]
    fn perfect_and_hopeless_tests() {
        let p = profile("tecnologos-opi-d3");
        assert!((score(&p, &items("all", 100, 0, 0), &[]).unwrap().total - 20.0).abs() < 1e-12);
        let worst = score(&p, &items("all", 0, 100, 0), &[]).unwrap();
        assert_eq!(worst.total, 0.0, "the total never goes below zero");
        assert!(worst.net < 0.0, "but the net is reported as it is");
    }

    #[test]
    fn tecnologos_2023_uses_its_own_rules() {
        // 70 questions, 25 % penalty: 56 − 12 × 0.25 = 53 net → 53 × 20/70.
        let r = score(&profile("tecnologos-opi-d3-2023"), &items("all", 56, 12, 2), &[]).unwrap();
        assert!((r.total - 53.0 * 20.0 / 70.0).abs() < 1e-12);
        assert!(r.passed);
    }

    #[test]
    fn tse_general_block_needs_its_own_minimum() {
        let p = profile("tse-opi-d3");
        // Perfect specific block (60 × 50/90 = 33.3) but only 12 correct in the general one (6.67 < 7).
        let mut main = items("especifico", 60, 0, 0);
        main.extend(items("general", 12, 0, 18));
        let r = score(&p, &main, &[]).unwrap();
        assert!(r.total > 25.0, "the total alone would pass: {}", r.total);
        assert!(!r.passed);
        assert!(matches!(&r.failures[..], [Failure::SectionBelowMin { section, .. }] if section == "general"));

        // With 13 correct the general block reaches 7.22 and the exam is passed.
        let mut main = items("especifico", 60, 0, 0);
        main.extend(items("general", 13, 0, 17));
        assert!(score(&p, &main, &[]).unwrap().passed);
    }

    #[test]
    fn annulled_questions_take_reserves_in_order() {
        let p = profile("tecnologos-opi-d3");
        let mut main = items("all", 3, 0, 0);
        main.push(Item::annulled("all"));
        let reserve = vec![
            Item::annulled("all"), // an annulled reserve is skipped
            Item::new("all", Outcome::Correct),
            Item::new("all", Outcome::Wrong),
        ];
        let r = score(&p, &main, &reserve).unwrap();
        assert_eq!((r.annulled, r.reserves_used), (1, 1));
        assert_eq!((r.correct, r.wrong), (4, 0));
    }

    #[test]
    fn annulled_without_reserve_is_dropped_and_value_stays_nominal() {
        let p = profile("tecnologos-opi-d3");
        let mut main = items("all", 10, 0, 0);
        main.push(Item::annulled("all"));
        let r = score(&p, &main, &[]).unwrap();
        assert_eq!((r.annulled, r.reserves_used, r.correct), (1, 0, 10));
        assert!((r.total - 2.0).abs() < 1e-12, "each question is still worth 0.2");
    }

    #[test]
    fn reserve_counts_in_the_section_it_replaces() {
        let p = profile("tse-opi-d3");
        let main = vec![Item::annulled("general")];
        let reserve = vec![Item::new("especifico", Outcome::Correct)];
        let r = score(&p, &main, &reserve).unwrap();
        let general = r.sections.iter().find(|s| s.id == "general").unwrap();
        assert_eq!(general.correct, 1);
    }

    #[test]
    fn unknown_section_is_an_error() {
        let p = profile("tecnologos-opi-d3");
        let err = score(&p, &[Item::new("nope", Outcome::Correct)], &[]).unwrap_err();
        assert_eq!(err, ScoreError::UnknownSection("nope".into()));
    }

    #[test]
    fn guessing_rule_from_the_guide() {
        let third: crate::Fraction = "1/3".parse().unwrap();
        assert!(expected_value_of_guess(4, third).abs() < 1e-12, "blind guess is neutral");
        assert!(expected_value_of_guess(3, third) > 0.0, "ruling out one option makes it positive");
        assert!((expected_value_of_guess(2, third) - 1.0 / 3.0).abs() < 1e-12);
        assert_eq!(expected_value_of_guess(0, third), 0.0);
    }

    fn outcome_strategy() -> impl Strategy<Value = Outcome> {
        prop_oneof![Just(Outcome::Correct), Just(Outcome::Wrong), Just(Outcome::Blank)]
    }

    fn total(p: &ExamProfile, outcomes: &[Outcome]) -> f64 {
        let main: Vec<Item> = outcomes.iter().map(|&o| Item::new("all", o)).collect();
        score(p, &main, &[]).unwrap().total
    }

    proptest! {
        #[test]
        fn score_stays_within_the_scale(outcomes in prop::collection::vec(outcome_strategy(), 0..=100)) {
            let p = profile("tecnologos-opi-d3");
            let t = total(&p, &outcomes);
            prop_assert!((0.0..=p.scoring.max_score + 1e-9).contains(&t));
        }

        #[test]
        fn improving_one_answer_never_lowers_the_score(
            outcomes in prop::collection::vec(outcome_strategy(), 1..=100),
            idx in any::<prop::sample::Index>(),
        ) {
            let p = profile("tecnologos-opi-d3");
            let i = idx.index(outcomes.len());
            let before = total(&p, &outcomes);
            // Wrong → Blank → Correct is an improvement at each step.
            let better = match outcomes[i] {
                Outcome::Wrong => Outcome::Blank,
                Outcome::Blank => Outcome::Correct,
                Outcome::Correct => Outcome::Correct,
            };
            let mut improved = outcomes.clone();
            improved[i] = better;
            prop_assert!(total(&p, &improved) + 1e-9 >= before);
        }

        #[test]
        fn counts_always_add_up(outcomes in prop::collection::vec(outcome_strategy(), 0..=100)) {
            let p = profile("tecnologos-opi-d3");
            let main: Vec<Item> = outcomes.iter().map(|&o| Item::new("all", o)).collect();
            let r = score(&p, &main, &[]).unwrap();
            prop_assert_eq!((r.correct + r.wrong + r.blank) as usize, outcomes.len());
        }
    }
}
