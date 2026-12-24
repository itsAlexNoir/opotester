//! How well does the topic suggester do on the user's own bank? Hold out 20 % of the tagged
//! questions, learn from the rest, and see where the true topic ranks. Skipped without the bank.

use std::path::Path;

use opotester_core::{TopicSuggester, builtin};
use opotester_import::scan;

#[test]
fn held_out_questions_get_their_topic_suggested() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../source_materials/temas/D3");
    let Ok(preview) = scan(&dir, "tec-d3") else {
        eprintln!("skipped");
        return;
    };
    let syllabus = builtin::syllabi().unwrap().into_iter().find(|s| s.id == "tec-d3").unwrap();
    let mut train = Vec::new();
    let mut test = Vec::new();
    for (i, d) in preview.drafts().enumerate() {
        let text = format!("{} {}", d.stem, d.options.join(" "));
        let topic = d.topics[0].number;
        if i % 5 == 0 { test.push((topic, text)) } else { train.push((topic, text)) }
    }
    let with_bank = TopicSuggester::new(&syllabus, &train);
    let titles_only = TopicSuggester::new(&syllabus, &[]);
    let rank = |s: &TopicSuggester, topic: u32, text: &str| s.suggest(text, 60).iter().position(|x| x.topic == topic);
    let (mut top1, mut top3, mut top1_titles) = (0, 0, 0);
    for (topic, text) in &test {
        match rank(&with_bank, *topic, text) {
            Some(0) => { top1 += 1; top3 += 1 }
            Some(r) if r < 3 => top3 += 1,
            _ => {}
        }
        top1_titles += usize::from(rank(&titles_only, *topic, text) == Some(0));
    }
    let n = test.len() as f64;
    eprintln!("held-out {}: top-1 {:.1}%  top-3 {:.1}%  (titles only: top-1 {:.1}%)", test.len(), top1 as f64 / n * 100.0, top3 as f64 / n * 100.0, top1_titles as f64 / n * 100.0);
    assert!(top3 as f64 / n > 0.70, "top-3 accuracy {:.1}%", top3 as f64 / n * 100.0);
    assert!(top1 as f64 / n > 0.50, "top-1 accuracy {:.1}%", top1 as f64 / n * 100.0);
    assert!(top1 > top1_titles * 2, "learning from the bank must clearly beat titles alone");
}
