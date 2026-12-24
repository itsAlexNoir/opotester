//! Profiles and syllabi shipped inside the binary (`profiles/` at the workspace root).

use crate::mapping::{MappingError, TopicMapping};
use crate::profile::{ExamProfile, ProfileError};
use crate::syllabus::{Syllabus, SyllabusError};

const SYLLABI: &[&str] = &[
    include_str!("../../../profiles/syllabi/tec-d3.json"),
    include_str!("../../../profiles/syllabi/tse-d3.json"),
];

const PROFILES: &[&str] = &[
    include_str!("../../../profiles/tecnologos-opi-d3.json"),
    include_str!("../../../profiles/tecnologos-opi-d3-2023.json"),
    include_str!("../../../profiles/tse-opi-d3.json"),
];

const MAPPING: &str = include_str!("../../../profiles/topic_mapping.json");

/// Profile selected the first time the app starts.
pub const DEFAULT_PROFILE_ID: &str = "tecnologos-opi-d3";

pub fn syllabi() -> Result<Vec<Syllabus>, SyllabusError> {
    SYLLABI.iter().map(|t| Syllabus::from_json(t)).collect()
}

pub fn topic_mapping() -> Result<TopicMapping, MappingError> {
    TopicMapping::from_json(MAPPING)
}

/// Built-in profiles, each checked against its syllabus.
pub fn profiles() -> Result<Vec<ExamProfile>, ProfileError> {
    let syllabi = syllabi().map_err(|e| ProfileError::Json(e.to_string()))?;
    PROFILES
        .iter()
        .map(|t| {
            let p = ExamProfile::from_json(t)?;
            match syllabi.iter().find(|s| s.id == p.syllabus) {
                Some(s) => p.validate_against(s)?,
                None => {
                    return Err(ProfileError::Invalid(p.id.clone(), format!("temario «{}» desconocido", p.syllabus)));
                }
            }
            Ok(p)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syllabi_match_the_published_temarios() {
        let s = syllabi().unwrap();
        let tec = s.iter().find(|s| s.id == "tec-d3").unwrap();
        let tse = s.iter().find(|s| s.id == "tse-d3").unwrap();
        assert_eq!((tec.blocks.len(), tec.topic_count()), (11, 60));
        assert_eq!((tse.blocks.len(), tse.topic_count()), (15, 64));
        assert_eq!(tec.topic(12).unwrap().title, "Pruebas de hipótesis: t-student, chi-cuadrado, ANOVA.");
        assert_eq!(tse.block_of(24).unwrap().scope, Some(crate::Scope::General));
        assert_eq!(tse.block_of(25).unwrap().scope, Some(crate::Scope::Specific));
    }

    #[test]
    fn profiles_are_valid_and_have_the_documented_sizes() {
        let p = profiles().unwrap();
        let by_id = |id: &str| p.iter().find(|p| p.id == id).unwrap();
        assert_eq!((by_id("tecnologos-opi-d3").total_questions(), by_id("tecnologos-opi-d3").total_reserve()), (100, 5));
        assert_eq!(by_id("tecnologos-opi-d3").time_limit_min, Some(90));
        assert_eq!((by_id("tecnologos-opi-d3-2023").total_questions(), by_id("tecnologos-opi-d3-2023").time_limit_min), (70, Some(75)));
        assert_eq!(by_id("tse-opi-d3").total_questions(), 90);
        assert!(by_id("tse-opi-d3").needs_verification("penalty_per_wrong"));
        assert!(p.iter().any(|p| p.id == DEFAULT_PROFILE_ID));
    }

    #[test]
    fn tse_sections_cover_the_whole_syllabus_without_overlap() {
        let tse = profiles().unwrap().into_iter().find(|p| p.id == "tse-opi-d3").unwrap();
        let ranges: Vec<_> = tse.sections.iter().map(|s| s.topics.unwrap()).collect();
        assert_eq!((ranges[0].from, ranges[0].to, ranges[1].from, ranges[1].to), (1, 24, 25, 64));
    }

    /// The tribunal's published 2023 results reproduce exactly with the profile: the 0–20 scale and
    /// the 25 % penalty are confirmed, with question 1 annulled and replaced by reserve question 71.
    #[test]
    fn the_2023_profile_reproduces_the_published_scores() {
        use crate::scoring::{Item, Outcome, score};
        let p = profiles().unwrap().into_iter().find(|p| p.id == "tecnologos-opi-d3-2023").unwrap();
        // (correct, wrong, blank, published points)
        for (c, w, b, points) in [(47u32, 23u32, 0u32, 11.79), (51, 14, 5, 13.57), (53, 15, 2, 14.07), (45, 14, 11, 11.86), (45, 10, 15, 12.14), (40, 8, 22, 10.86)] {
            let mut items: Vec<Item> = Vec::new();
            items.extend((0..c).map(|_| Item::new("all", Outcome::Correct)));
            items.extend((0..w).map(|_| Item::new("all", Outcome::Wrong)));
            items.extend((0..b).map(|_| Item::new("all", Outcome::Blank)));
            assert_eq!(items.len(), 70);
            let r = score(&p, &items, &[]).unwrap();
            assert!((r.total - points).abs() < 0.006, "{c}/{w}/{b}: got {:.4}, published {points}", r.total);
        }
        assert!(!p.needs_verification("max_score") && !p.needs_verification("penalty_per_wrong"));
        assert!(p.needs_verification("pass_min"));
    }
}
