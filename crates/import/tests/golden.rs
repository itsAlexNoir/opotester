//! Golden snapshots of the parser output for one file of each layout.
//! Review changes with `cargo insta review`.

use opotester_import::parse_markdown;

fn snapshot(name: &str) -> opotester_import::ParsedFile {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    parse_markdown(name, &std::fs::read_to_string(path).unwrap(), "tec-d3")
}

#[test]
fn keyed_paragraph_layout() {
    insta::assert_json_snapshot!(snapshot("03_formato_a_preguntas.md"));
}

#[test]
fn marked_layout() {
    insta::assert_json_snapshot!(snapshot("45_formato_b_preguntas.md"));
}
