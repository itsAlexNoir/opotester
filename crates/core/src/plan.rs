//! Building a test: configuration, and the pure selection of which questions go in it.
//!
//! The store supplies [`Candidate`]s (what is known about each question); [`plan`] picks and orders
//! them. Everything is deterministic for a given seed, so it is testable without a database.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::profile::ExamProfile;
use crate::rng::Rng;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Answers are hidden until the end; the real exam's rules.
    Exam,
    /// Instant feedback after each answer.
    Practice,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Exam => "exam",
            Mode::Practice => "practice",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "exam" => Some(Mode::Exam),
            "practice" => Some(Mode::Practice),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Timer {
    None,
    Countdown { minutes: u32 },
    Stopwatch,
}

/// Which questions are eligible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Subset {
    #[default]
    Any,
    /// Never answered in a finished test or practice.
    Unseen,
    /// Last answer was wrong.
    Failed,
    /// Marked as doubtful in some test.
    Flagged,
    /// Spaced review says it is time to see it again.
    Due,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weighting {
    #[default]
    Uniform,
    /// Favours topics where the user's record is weakest.
    Weak,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestConfig {
    /// Display name of the preset the test started from.
    pub label: String,
    pub mode: Mode,
    /// Number of questions (ignored when `official` is set: the profile decides).
    pub count: u32,
    /// Follow the profile's sections and sizes exactly.
    #[serde(default)]
    pub official: bool,
    /// Restrict to these topic numbers of the profile's syllabus; empty means all.
    #[serde(default)]
    pub topics: Vec<u32>,
    #[serde(default)]
    pub subset: Subset,
    /// Restrict to exactly these questions (e.g. «repasar las falladas de este test»); empty means no restriction.
    #[serde(default)]
    pub ids: Vec<i64>,
    /// Restrict to questions of official exams: `None` means the whole bank, `Some([])` any
    /// imported exam, `Some(ids)` only these exams.
    #[serde(default)]
    pub exams: Option<Vec<String>>,
    #[serde(default)]
    pub weighting: Weighting,
    /// Failed and due questions first, then never-seen ones, then the rest.
    #[serde(default)]
    pub review_first: bool,
    pub timer: Timer,
    /// End the test by itself when a countdown reaches zero.
    #[serde(default = "yes")]
    pub auto_submit: bool,
    #[serde(default = "yes")]
    pub shuffle_questions: bool,
    #[serde(default)]
    pub shuffle_options: bool,
}

fn yes() -> bool {
    true
}

impl TestConfig {
    /// The full mock exam: the profile's own size, sections and time.
    pub fn official(profile: &ExamProfile) -> Self {
        Self {
            label: "Simulacro oficial".into(),
            mode: Mode::Exam,
            count: profile.total_questions(),
            official: true,
            topics: vec![],
            subset: Subset::Any,
            ids: vec![],
            exams: None,
            weighting: Weighting::Uniform,
            review_first: false,
            timer: profile.time_limit_min.map_or(Timer::Stopwatch, |minutes| Timer::Countdown { minutes }),
            auto_submit: true,
            shuffle_questions: true,
            shuffle_options: false,
        }
    }

    /// 40 mixed questions with feedback: failed and due ones first, then new ones.
    pub fn weekly_review() -> Self {
        Self {
            label: "Repaso semanal".into(),
            mode: Mode::Practice,
            count: 40,
            official: false,
            topics: vec![],
            subset: Subset::Any,
            ids: vec![],
            exams: None,
            weighting: Weighting::Weak,
            review_first: true,
            timer: Timer::None,
            auto_submit: false,
            shuffle_questions: true,
            shuffle_options: false,
        }
    }

    pub fn practice(label: &str, count: u32) -> Self {
        Self { label: label.into(), count, ..Self::weekly_review() }
    }

    /// Practice over exactly these questions, in bank order.
    pub fn of_questions(label: &str, ids: Vec<i64>) -> Self {
        Self { count: ids.len() as u32, ids, weighting: Weighting::Uniform, review_first: false, shuffle_questions: false, ..Self::practice(label, 0) }
    }

    /// Practice drawn only from questions of official exams (`exams` empty = every exam).
    pub fn from_official_exams(label: &str, count: u32, exams: Vec<String>) -> Self {
        Self { exams: Some(exams), weighting: Weighting::Uniform, review_first: false, ..Self::practice(label, count) }
    }
}

/// What the store knows about one question that could go in the test.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub id: i64,
    /// Topic numbers in the profile's syllabus (direct tags plus the TEC↔TSE mapping).
    pub topics: Vec<u32>,
    pub n_options: u8,
    pub seen: bool,
    pub failed: bool,
    pub flagged: bool,
    pub due: bool,
    /// 0 = the user knows this topic well, 1 = knows it badly (0.5 when there is no record).
    pub weakness: f64,
    /// Ids of the official exams this question appeared in (not annulled there).
    pub exams: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedItem {
    pub question_id: i64,
    pub section_id: String,
    /// Original option indices in the order they are shown.
    pub option_order: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortfall {
    pub section_id: String,
    pub wanted: u32,
    pub got: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub items: Vec<PlannedItem>,
    pub shortfalls: Vec<Shortfall>,
    /// Profile to score this test with: the real one when the test has its exact shape,
    /// otherwise a proportional copy.
    pub scoring: ExamProfile,
}

const ALL: &str = "all";

fn eligible(c: &Candidate, cfg: &TestConfig) -> bool {
    let subset = match cfg.subset {
        Subset::Any => true,
        Subset::Unseen => !c.seen,
        Subset::Failed => c.failed,
        Subset::Flagged => c.flagged,
        Subset::Due => c.due,
    };
    let origin = cfg.exams.as_ref().is_none_or(|want| !c.exams.is_empty() && (want.is_empty() || c.exams.iter().any(|e| want.contains(e))));
    subset && origin && (cfg.ids.is_empty() || cfg.ids.contains(&c.id)) && (cfg.topics.is_empty() || c.topics.iter().any(|t| cfg.topics.contains(t)))
}

/// How many questions could go in a test with these settings, ignoring how many were asked for.
pub fn available(cfg: &TestConfig, candidates: &[Candidate]) -> usize {
    candidates.iter().filter(|c| eligible(c, cfg)).count()
}

/// Draws up to `n` of `pool` without replacement, tier by tier, weighted inside a tier
/// (Efraimidis–Spirakis: the largest `ln(u)/w` wins).
fn draw(pool: &[&Candidate], n: usize, cfg: &TestConfig, rng: &mut Rng) -> Vec<i64> {
    let tier_of = |c: &Candidate| -> u8 {
        if !cfg.review_first || c.failed || c.due {
            0
        } else if !c.seen {
            1
        } else {
            2
        }
    };
    let weight = |c: &Candidate| match cfg.weighting {
        Weighting::Uniform => 1.0,
        Weighting::Weak => 0.25 + 2.0 * c.weakness.clamp(0.0, 1.0),
    };
    let mut picked = Vec::with_capacity(n);
    for tier in 0..=2u8 {
        if picked.len() >= n {
            break;
        }
        let mut keyed: Vec<(f64, i64)> =
            pool.iter().filter(|c| tier_of(c) == tier).map(|c| (rng.unit().ln() / weight(c), c.id)).collect();
        keyed.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        picked.extend(keyed.into_iter().take(n - picked.len()).map(|(_, id)| id));
    }
    picked
}

/// Chooses and orders the questions of a test.
pub fn plan(profile: &ExamProfile, cfg: &TestConfig, candidates: &[Candidate], seed: u64) -> Plan {
    let mut rng = Rng::new(seed);
    let usable: Vec<&Candidate> = candidates.iter().filter(|c| eligible(c, cfg)).collect();
    let mut chosen: Vec<(i64, String)> = Vec::new();
    let mut shortfalls = Vec::new();

    if cfg.official {
        let mut used: HashSet<i64> = HashSet::new();
        for s in &profile.sections {
            let pool: Vec<&Candidate> = usable
                .iter()
                .copied()
                .filter(|c| !used.contains(&c.id) && s.topics.is_none_or(|r| c.topics.iter().any(|t| r.contains(*t))))
                .collect();
            let ids = draw(&pool, s.questions as usize, cfg, &mut rng);
            if (ids.len() as u32) < s.questions {
                shortfalls.push(Shortfall { section_id: s.id.clone(), wanted: s.questions, got: ids.len() as u32 });
            }
            used.extend(&ids);
            chosen.extend(ids.into_iter().map(|id| (id, s.id.clone())));
        }
    } else {
        let ids = draw(&usable, cfg.count as usize, cfg, &mut rng);
        if (ids.len() as u32) < cfg.count {
            shortfalls.push(Shortfall { section_id: ALL.into(), wanted: cfg.count, got: ids.len() as u32 });
        }
        chosen.extend(ids.into_iter().map(|id| (id, ALL.to_string())));
    }

    // A short official test cannot be scored with the real section rules.
    let exact = cfg.official && shortfalls.is_empty();
    if cfg.official && !exact {
        for item in &mut chosen {
            item.1 = ALL.into();
        }
    }
    let scoring = if exact { profile.clone() } else { profile.scaled(chosen.len() as u32) };

    if cfg.shuffle_questions {
        rng.shuffle(&mut chosen);
    } else {
        chosen.sort_by_key(|(id, _)| *id);
    }
    let n_options = |id: i64| candidates.iter().find(|c| c.id == id).map_or(4, |c| c.n_options);
    let items = chosen
        .into_iter()
        .map(|(question_id, section_id)| {
            let mut order: Vec<u8> = (0..n_options(question_id)).collect();
            if cfg.shuffle_options {
                rng.shuffle(&mut order);
            }
            PlannedItem { question_id, section_id, option_order: order }
        })
        .collect();
    Plan { items, shortfalls, scoring }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin;

    fn tec() -> ExamProfile {
        builtin::profiles().unwrap().into_iter().find(|p| p.id == "tecnologos-opi-d3").unwrap()
    }

    fn tse() -> ExamProfile {
        builtin::profiles().unwrap().into_iter().find(|p| p.id == "tse-opi-d3").unwrap()
    }

    fn cand(id: i64, topic: u32) -> Candidate {
        Candidate { id, topics: vec![topic], n_options: 4, seen: false, failed: false, flagged: false, due: false, weakness: 0.5, exams: vec![] }
    }

    fn bank(n: i64) -> Vec<Candidate> {
        (1..=n).map(|i| cand(i, (i % 60 + 1) as u32)).collect()
    }

    fn ids(p: &Plan) -> Vec<i64> {
        p.items.iter().map(|i| i.question_id).collect()
    }

    #[test]
    fn config_roundtrips_through_json() {
        let c = TestConfig::official(&tec());
        let back: TestConfig = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(c, back);
        assert_eq!(c.timer, Timer::Countdown { minutes: 90 });
    }

    #[test]
    fn same_seed_same_test_different_seed_different_test() {
        let (p, b) = (tec(), bank(300));
        let cfg = TestConfig::practice("x", 20);
        assert_eq!(ids(&plan(&p, &cfg, &b, 1)), ids(&plan(&p, &cfg, &b, 1)));
        assert_ne!(ids(&plan(&p, &cfg, &b, 1)), ids(&plan(&p, &cfg, &b, 2)));
    }

    #[test]
    fn official_tecnologos_has_100_distinct_questions_and_the_real_profile() {
        let (p, b) = (tec(), bank(300));
        let plan = plan(&p, &TestConfig::official(&p), &b, 9);
        assert_eq!(plan.items.len(), 100);
        assert!(plan.shortfalls.is_empty());
        assert_eq!(plan.scoring, p);
        let unique: HashSet<_> = ids(&plan).into_iter().collect();
        assert_eq!(unique.len(), 100);
    }

    #[test]
    fn official_tse_respects_the_section_topic_ranges() {
        let p = tse();
        let b: Vec<Candidate> = (1..=400).map(|i| cand(i, (i % 64 + 1) as u32)).collect();
        let plan = plan(&p, &TestConfig::official(&p), &b, 4);
        assert_eq!(plan.items.len(), 90);
        let general = plan.items.iter().filter(|i| i.section_id == "general").count();
        assert_eq!(general, 30);
        for i in &plan.items {
            let c = b.iter().find(|c| c.id == i.question_id).unwrap();
            let range = p.section(&i.section_id).unwrap().topics.unwrap();
            assert!(range.contains(c.topics[0]), "question {} topic {} outside {:?}", c.id, c.topics[0], range);
        }
    }

    #[test]
    fn a_bank_too_small_falls_back_to_a_proportional_profile() {
        let p = tec();
        let plan = plan(&p, &TestConfig::official(&p), &bank(40), 1);
        assert_eq!(plan.items.len(), 40);
        assert_eq!(plan.shortfalls, vec![Shortfall { section_id: "all".into(), wanted: 100, got: 40 }]);
        assert!(plan.items.iter().all(|i| i.section_id == "all"));
        assert_eq!(plan.scoring.total_questions(), 40);
        assert_eq!(plan.scoring.scoring.max_score, 20.0, "stays on the exam's own scale");
        assert_eq!(plan.scoring.scoring.pass_min, 10.0);
    }

    #[test]
    fn scaled_profile_scores_like_the_real_one() {
        use crate::scoring::{Item, Outcome, score};
        let p = tec();
        let scaled = p.scaled(10);
        let items: Vec<Item> = (0..10).map(|i| Item::new("all", if i < 7 { Outcome::Correct } else if i < 9 { Outcome::Wrong } else { Outcome::Blank })).collect();
        let r = score(&scaled, &items, &[]).unwrap();
        // net 7 − 2/3 over 10 questions on a 20-point scale.
        assert!((r.total - (7.0 - 2.0 / 3.0) / 10.0 * 20.0).abs() < 1e-9, "{}", r.total);
        assert_eq!(r.max, 20.0);
        assert!(r.passed);
    }

    #[test]
    fn subsets_and_topics_filter_the_pool() {
        let p = tec();
        let mut b = bank(100);
        for c in b.iter_mut().take(10) {
            c.failed = true;
        }
        for c in b.iter_mut().skip(10).take(5) {
            c.seen = true;
        }
        let mut cfg = TestConfig::practice("x", 50);
        cfg.subset = Subset::Failed;
        let r = plan(&p, &cfg, &b, 1);
        assert_eq!(r.items.len(), 10, "only the failed ones exist");
        assert_eq!(r.shortfalls.len(), 1);
        cfg.subset = Subset::Unseen;
        cfg.count = 100;
        assert_eq!(plan(&p, &cfg, &b, 1).items.len(), 95);
        cfg.subset = Subset::Any;
        cfg.topics = vec![5];
        let r = plan(&p, &cfg, &b, 1);
        assert!(r.items.iter().all(|i| b[(i.question_id - 1) as usize].topics.contains(&5)));
        assert!(!r.items.is_empty());
    }

    #[test]
    fn review_first_puts_failed_and_due_before_new_before_old() {
        let p = tec();
        let mut b = bank(60);
        for c in b.iter_mut().take(5) {
            c.failed = true;
            c.seen = true;
        }
        for c in b.iter_mut().skip(5).take(5) {
            c.due = true;
            c.seen = true;
        }
        for c in b.iter_mut().skip(10).take(30) {
            c.seen = true; // old, fine
        }
        let mut cfg = TestConfig::weekly_review();
        cfg.count = 25;
        cfg.weighting = Weighting::Uniform;
        let r = plan(&p, &cfg, &b, 5);
        let got: HashSet<i64> = ids(&r).into_iter().collect();
        assert!((1..=10).all(|i| got.contains(&i)), "every failed/due question made it");
        let unseen = b.iter().filter(|c| !c.seen).count();
        assert_eq!(unseen, 20);
        assert!((41..=60).filter(|i| got.contains(i)).count() == 15, "then new ones fill the rest before old ones");
        assert!((11..=40).all(|i| !got.contains(&i)));
    }

    #[test]
    fn weak_weighting_favours_weak_topics() {
        let p = tec();
        let mut b = bank(200);
        for c in b.iter_mut() {
            c.weakness = if c.id <= 100 { 1.0 } else { 0.0 };
        }
        let mut cfg = TestConfig::practice("x", 40);
        cfg.review_first = false;
        cfg.weighting = Weighting::Weak;
        let mut weak = 0;
        for seed in 0..20 {
            weak += ids(&plan(&p, &cfg, &b, seed)).iter().filter(|i| **i <= 100).count();
        }
        // weight 2.25 vs 0.25: about 90% of picks should be weak.
        assert!(weak > 20 * 40 * 7 / 10, "weak picks: {weak} of {}", 20 * 40);
    }

    #[test]
    fn a_list_of_ids_restricts_the_test_and_available_counts_them() {
        let p = tec();
        let b = bank(100);
        let cfg = TestConfig::of_questions("falladas", vec![5, 9, 33, 1000]);
        assert_eq!(available(&cfg, &b), 3, "1000 is not in the bank");
        let r = plan(&p, &cfg, &b, 2);
        assert_eq!(ids(&r), vec![5, 9, 33], "bank order, no shuffle");
        assert_eq!(available(&TestConfig::practice("x", 5), &b), 100);
    }

    #[test]
    fn official_origin_keeps_only_questions_of_the_chosen_exams() {
        let p = tec();
        let mut b = bank(100);
        for c in b.iter_mut().take(20) {
            c.exams = vec!["tec-2023".into()];
        }
        for c in b.iter_mut().skip(15).take(15) {
            c.exams.push("tec-2025".into());
        }
        // 1–14 only 2023, 15–20 both, 21–30 only 2025, 31–100 own bank.
        let any = TestConfig::from_official_exams("x", 100, vec![]);
        assert_eq!(available(&any, &b), 30);
        let r = plan(&p, &any, &b, 3);
        assert!(r.items.iter().all(|i| i.question_id <= 30), "nothing from the own bank");
        assert_eq!(available(&TestConfig::from_official_exams("x", 100, vec!["tec-2023".into()]), &b), 20);
        assert_eq!(available(&TestConfig::from_official_exams("x", 100, vec!["tec-2025".into()]), &b), 15);
        assert_eq!(available(&TestConfig::from_official_exams("x", 100, vec!["tec-2023".into(), "tec-2025".into()]), &b), 30);
        assert_eq!(available(&TestConfig::from_official_exams("x", 100, vec!["nope".into()]), &b), 0);
        // Other filters still apply on top.
        let mut cfg = TestConfig::from_official_exams("x", 100, vec![]);
        b[0].failed = true;
        b[40].failed = true;
        cfg.subset = Subset::Failed;
        assert_eq!(ids(&plan(&p, &cfg, &b, 1)), vec![1]);
        // The whole bank is the default, and old saved configs still read.
        assert_eq!(available(&TestConfig::practice("x", 5), &b), 100);
        let old: TestConfig = serde_json::from_str(r#"{"label":"x","mode":"practice","count":5,"timer":{"kind":"none"}}"#).unwrap();
        assert_eq!(old.exams, None);
    }

    #[test]
    fn option_order_is_a_permutation_only_when_asked() {
        let p = tec();
        let b = bank(50);
        let mut cfg = TestConfig::practice("x", 30);
        assert!(plan(&p, &cfg, &b, 1).items.iter().all(|i| i.option_order == [0, 1, 2, 3]));
        cfg.shuffle_options = true;
        let r = plan(&p, &cfg, &b, 1);
        assert!(r.items.iter().any(|i| i.option_order != [0, 1, 2, 3]));
        for i in &r.items {
            let mut o = i.option_order.clone();
            o.sort_unstable();
            assert_eq!(o, [0, 1, 2, 3]);
        }
    }

    #[test]
    fn without_shuffle_questions_come_in_bank_order() {
        let p = tec();
        let mut cfg = TestConfig::practice("x", 20);
        cfg.shuffle_questions = false;
        let got = ids(&plan(&p, &cfg, &bank(80), 3));
        let mut sorted = got.clone();
        sorted.sort_unstable();
        assert_eq!(got, sorted);
    }
}
