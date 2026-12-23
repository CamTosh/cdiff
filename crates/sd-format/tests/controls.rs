//! JSON, TOON and text all expose the additive control-node layer.

use sd_core::model::{ControlKind, Language, SourceRange};
use sd_core::schema::{
    ChangeType, ConfidenceBucket, ControlChange, ControlCoverage, ControlLocation, DiffResponse,
    EffectiveMode, Stats,
};
use sd_format::{render, Format};

fn location(expression: &str) -> ControlLocation {
    ControlLocation {
        file: "src/retry.ts".to_string(),
        id: "ctl_test".to_string(),
        kind: ControlKind::If,
        expression: expression.to_string(),
        expression_hash: "00".repeat(32),
        enclosing: Some("retry".to_string()),
        container: None,
        range: SourceRange {
            start_line: 2,
            start_column: 7,
            end_line: 2,
            end_column: 20,
        },
        branch_path: vec!["if:then".to_string()],
        label: None,
    }
}

fn response() -> DiffResponse {
    let change = ControlChange {
        id: "cctl_test".to_string(),
        kind: ChangeType::Modify,
        control_kind: ControlKind::If,
        language: Language::TypeScript,
        expression: "amount > 2".to_string(),
        old: Some(location("amount > 1")),
        new: Some(location("amount > 2")),
        confidence: 0.9,
        confidence_bucket: Some(ConfidenceBucket::High),
        evidence: vec!["expression_changed".to_string()],
        attributes: Default::default(),
    };
    let mut response = DiffResponse::new(
        Language::TypeScript,
        EffectiveMode::Fast,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Stats::default(),
        Vec::new(),
    );
    response.control_changes = vec![change];
    response.control_coverage = ControlCoverage::new(1, 1, 0);
    response
}

#[test]
fn control_rows_appear_in_json_toon_and_text() {
    let response = response();

    let json = render(&response, Format::Json, false).unwrap();
    assert!(json.contains("\"control_changes\""), "{json}");
    assert!(json.contains("\"control_coverage\""), "{json}");
    assert!(json.contains("\"expression\":\"amount > 2\""), "{json}");

    let toon = render(&response, Format::Toon, false).unwrap();
    assert!(toon.contains("control_coverage:"), "{toon}");
    assert!(
        toon.contains("langs=typescript,javascript,tsx nodes_old=1 nodes_new=1 unsupported=0"),
        "{toon}"
    );
    assert!(toon.contains("controls[1]"), "{toon}");
    assert!(toon.contains("amount > 2"), "{toon}");
    assert!(toon.contains("if:then"), "{toon}");

    let text = render(&response, Format::Text, false).unwrap();
    assert!(text.contains("control:if"), "{text}");
    assert!(text.contains("amount > 2"), "{text}");
}
