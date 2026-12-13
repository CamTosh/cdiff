use sd_core::model::Language;
use sd_core::schema::{DiffResponse, EffectiveMode, Stats};
use sd_format::{render, Format};

fn empty_response() -> DiffResponse {
    DiffResponse::new(
        Language::TypeScript,
        EffectiveMode::Fast,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Stats::default(),
        Vec::new(),
    )
}

#[test]
fn json_includes_risk_and_counts() {
    let json = render(&empty_response(), Format::Json, false).unwrap();
    assert!(json.contains("\"risk\""), "{json}");
    assert!(json.contains("\"counts\""), "{json}");
    assert!(json.contains("\"level\":\"low\""), "{json}");
}

#[test]
fn toon_includes_risk_and_counts() {
    let toon = render(&empty_response(), Format::Toon, false).unwrap();
    assert!(toon.contains("risk: low"), "{toon}");
    assert!(toon.contains("counts: add=0"), "{toon}");
}

#[test]
fn text_includes_risk_and_counts() {
    let text = render(&empty_response(), Format::Text, false).unwrap();
    assert!(text.contains("risk low"), "{text}");
    assert!(text.contains("counts add=0"), "{text}");
}

fn response_with_container_change() -> DiffResponse {
    use sd_core::model::{ContainerKind, SourceRange};
    use sd_core::schema::{ChangeType, ContainerChange, Location};
    let location = |line: u32, qualified_name: &str| Location {
        file: "a.cpp".to_string(),
        qualified_name: qualified_name.to_string(),
        range: SourceRange {
            start_line: line,
            start_column: 1,
            end_line: line + 2,
            end_column: 2,
        },
    };
    let mut attributes = std::collections::BTreeMap::new();
    attributes.insert("breaking".to_string(), serde_json::Value::Bool(true));
    attributes.insert("public".to_string(), serde_json::Value::Bool(true));
    let change = ContainerChange {
        id: "ctr_test".to_string(),
        kind: ChangeType::Rename,
        container_kind: ContainerKind::Namespace,
        name: "core".to_string(),
        old: Some(location(1, "app")),
        new: Some(location(1, "core")),
        confidence: 0.95,
        confidence_bucket: Some(sd_core::schema::ConfidenceBucket::High),
        evidence: vec!["container_renamed".to_string()],
        attributes,
    };
    DiffResponse::new(
        Language::Cpp,
        EffectiveMode::Fast,
        Vec::new(),
        vec![change],
        Vec::new(),
        Vec::new(),
        Stats::default(),
        Vec::new(),
    )
}

#[test]
fn json_includes_container_changes() {
    let json = render(&response_with_container_change(), Format::Json, false).unwrap();
    assert!(json.contains("\"container_changes\""), "{json}");
    assert!(json.contains("\"container_kind\":\"namespace\""), "{json}");
    assert!(json.contains("\"containers\":1"), "{json}");
}

#[test]
fn toon_includes_container_table() {
    let toon = render(&response_with_container_change(), Format::Toon, false).unwrap();
    assert!(toon.contains("container_changes"), "{toon}");
    assert!(toon.contains(",rename,ns,"), "{toon}");
}

#[test]
fn text_includes_container_changes() {
    let text = render(&response_with_container_change(), Format::Text, false).unwrap();
    assert!(text.contains("container:namespace"), "{text}");
    assert!(text.contains("container change"), "{text}");
}
