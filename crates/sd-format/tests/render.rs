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
        branch: None,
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

fn response_with_detail() -> DiffResponse {
    use sd_core::model::{SourceRange, SymbolKind};
    use sd_core::schema::{
        Change, ChangeHunk, ChangeType, Coverage, Impact, ImpactKind, ImpactSite, ImpactStatus,
        LineRange, Location,
    };
    let location = |file: &str, line: u32| Location {
        file: file.to_string(),
        qualified_name: "fetchUser".to_string(),
        range: SourceRange {
            start_line: line,
            start_column: 1,
            end_line: line + 2,
            end_column: 1,
        },
        branch: None,
    };
    let mut attributes = std::collections::BTreeMap::new();
    attributes.insert(
        "renamed_from".to_string(),
        serde_json::Value::String("fetchUser".to_string()),
    );
    let change = Change {
        id: "chg_test".to_string(),
        kind: ChangeType::Rename,
        symbol_kind: SymbolKind::Function,
        name: "getUser".to_string(),
        old: Some(location("src/api.ts", 1)),
        new: Some(location("src/api.ts", 1)),
        confidence: 0.97,
        confidence_bucket: Some(sd_core::schema::ConfidenceBucket::High),
        evidence: vec!["body_hash_equal".to_string()],
        attributes,
        hunks: vec![ChangeHunk {
            old: Some(LineRange::new(1, 1)),
            new: Some(LineRange::new(1, 1)),
            removed: vec!["export function fetchUser() {".to_string()],
            added: vec!["export function getUser() {".to_string()],
            truncated: false,
        }],
        hunks_truncated: false,
        impact: Some(Impact {
            kind: ImpactKind::StaleReferences,
            status: ImpactStatus::ReferencesFound,
            method: "text_scan",
            scope: "repo:worktree".to_string(),
            references: 1,
            code_references: 0,
            text_references: 1,
            sites: vec![ImpactSite {
                file: "README.md".to_string(),
                line: 2,
                column: 6,
                excerpt: "Uses fetchUser.".to_string(),
                kind: sd_core::schema::ReferenceKind::Comment,
            }],
            truncated: false,
            note: Some("textual scan".to_string()),
        }),
    };
    let mut response = DiffResponse::new(
        Language::TypeScript,
        EffectiveMode::Fast,
        vec![change],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Stats {
            files_changed: 2,
            semantic_changes: 1,
            files_parsed: 1,
            files_skipped: 1,
            ..Default::default()
        },
        Vec::new(),
    );
    response.coverage = Coverage {
        files_seen: 2,
        files_parsed: 1,
        files_skipped: 1,
        ..Default::default()
    };
    response
}

#[test]
fn json_exposes_hunks_impact_and_coverage() {
    let json = render(&response_with_detail(), Format::Json, false).unwrap();
    assert!(json.contains("\"hunks\""));
    assert!(json.contains("\"removed\":[\"export function fetchUser() {\"]"));
    assert!(json.contains("\"impact\""));
    assert!(json.contains("\"kind\":\"stale_references\""));
    assert!(json.contains("\"coverage\""));
    assert!(json.contains("\"files_skipped\":1"));
    assert!(json.contains("\"method\":\"text_scan\""));
}

#[test]
fn toon_exposes_hunks_impact_and_coverage() {
    let toon = render(&response_with_detail(), Format::Toon, false).unwrap();
    assert!(
        toon.contains("coverage: seen=2 parsed=1 skipped=1"),
        "{toon}"
    );
    assert!(toon.contains("hunks[1]"), "{toon}");
    assert!(toon.contains("impact[1]"), "{toon}");
    assert!(toon.contains("stale,found,1"), "{toon}");
    assert!(toon.contains("README.md:2"), "{toon}");
}

#[test]
fn text_exposes_hunks_and_impact_sites() {
    let text = render(&response_with_detail(), Format::Text, false).unwrap();
    assert!(text.contains("-export function fetchUser() {"), "{text}");
    assert!(text.contains("+export function getUser() {"), "{text}");
    assert!(
        text.contains("1 stale references (repo:worktree; code 0, text 1)"),
        "{text}"
    );
    assert!(text.contains("README.md:2"), "{text}");
    assert!(
        text.contains("coverage seen=2 parsed=1 skipped=1"),
        "{text}"
    );
}
