//! Characterization tests for the semantic matcher. These build symbols
//! directly so they pin matching behavior without depending on tree-sitter.

use sd_core::diff_units;
use sd_core::hash::{hash_identity, hash_tokens, shingles};
use sd_core::model::{
    FileUnit, Language, ParseQuality, SourceRange, Symbol, SymbolKind, SymbolMetadata, Token,
};
use sd_core::schema::{ChangeType, FileChangeType, Options};

fn symbol(file: &str, name: &str, body: &[&str], line: u32) -> Symbol {
    let signature_tokens = vec![Token::new("identifier", name, true)];
    let body_tokens: Vec<Token> = body
        .iter()
        .map(|token| Token::new("identifier", *token, true))
        .collect();
    let signature_hash = hash_tokens("sig:function", &signature_tokens);
    let body_hash = hash_tokens("body:function", &body_tokens);
    Symbol {
        id: format!("sym_{file}_{name}"),
        kind: SymbolKind::Function,
        name: name.to_string(),
        qualified_name: name.to_string(),
        parent: None,
        metadata: SymbolMetadata::default(),
        container: None,
        file: file.to_string(),
        range: SourceRange {
            start_line: line,
            start_column: 1,
            end_line: line,
            end_column: 2,
        },
        signature_text: format!("function {name}()"),
        signature_tokens,
        body_tokens: body_tokens.clone(),
        signature_hash,
        body_hash,
        identity_hash: hash_identity("function", name, &signature_hash, &body_hash),
        shingles: shingles(&body_tokens, 3),
        is_public: true,
        branch: None,
        parse_quality: ParseQuality::Ok,
    }
}

fn unit(path: &str, symbols: Vec<Symbol>) -> FileUnit {
    FileUnit::new(
        path,
        Language::TypeScript,
        "",
        symbols,
        ParseQuality::Ok,
        Vec::new(),
    )
}

#[test]
fn identical_symbols_produce_no_changes() {
    let old = unit(
        "src/a.ts",
        vec![symbol(
            "src/a.ts",
            "alpha",
            &["a", "+", "b", "*", "2", ";"],
            1,
        )],
    );
    let new = unit(
        "src/a.ts",
        vec![symbol(
            "src/a.ts",
            "alpha",
            &["a", "+", "b", "*", "2", ";"],
            1,
        )],
    );

    let result = diff_units(&old, &new, &Options::default());
    assert!(result.changes.is_empty(), "{:?}", result.changes);
    assert!(result.file_changes.is_empty());
}

#[test]
fn same_body_with_a_new_name_is_a_rename() {
    let body = ["a", "+", "b", "*", "2", ";"];
    let old = unit("src/a.ts", vec![symbol("src/a.ts", "alpha", &body, 1)]);
    let new = unit("src/a.ts", vec![symbol("src/a.ts", "beta", &body, 1)]);

    let result = diff_units(&old, &new, &Options::default());
    assert_eq!(result.changes.len(), 1, "{:?}", result.changes);
    let change = &result.changes[0];
    assert_eq!(change.kind, ChangeType::Rename);
    assert_eq!(change.old.as_ref().unwrap().qualified_name, "alpha");
    assert_eq!(change.new.as_ref().unwrap().qualified_name, "beta");
    assert_eq!(
        change.attributes.get("renamed_from"),
        Some(&serde_json::Value::String("alpha".to_string()))
    );
}

#[test]
fn unrelated_symbols_are_added_and_removed() {
    let old = unit(
        "src/a.ts",
        vec![symbol(
            "src/a.ts",
            "alpha",
            &["left", "right", "up", "down", "x", ";"],
            1,
        )],
    );
    let new = unit(
        "src/a.ts",
        vec![symbol(
            "src/a.ts",
            "omega",
            &["red", "green", "blue", "cyan", "y", ";"],
            9,
        )],
    );

    let result = diff_units(&old, &new, &Options::default());
    let kinds: Vec<_> = result.changes.iter().map(|change| change.kind).collect();
    assert_eq!(kinds.len(), 2, "{:?}", result.changes);
    assert!(kinds.contains(&ChangeType::Remove));
    assert!(kinds.contains(&ChangeType::Add));
}

#[test]
fn renames_pair_one_to_one() {
    let bodies = [
        ["a", "+", "1", "*", "2", ";"],
        ["b", "-", "2", "*", "3", ";"],
        ["c", "/", "3", "*", "4", ";"],
    ];
    let old = unit(
        "src/a.ts",
        bodies
            .iter()
            .enumerate()
            .map(|(idx, body)| symbol("src/a.ts", &format!("old_{idx}"), body, idx as u32 + 1))
            .collect(),
    );
    let new = unit(
        "src/a.ts",
        bodies
            .iter()
            .enumerate()
            .rev()
            .map(|(idx, body)| symbol("src/a.ts", &format!("new_{idx}"), body, idx as u32 + 1))
            .collect(),
    );

    let result = diff_units(&old, &new, &Options::default());
    assert_eq!(result.changes.len(), 3, "{:?}", result.changes);
    let mut old_names: Vec<_> = result
        .changes
        .iter()
        .map(|change| change.old.as_ref().unwrap().qualified_name.clone())
        .collect();
    let mut new_names: Vec<_> = result
        .changes
        .iter()
        .map(|change| change.new.as_ref().unwrap().qualified_name.clone())
        .collect();
    old_names.sort();
    new_names.sort();
    old_names.dedup();
    new_names.dedup();
    assert_eq!(old_names.len(), 3);
    assert_eq!(new_names.len(), 3);
    assert!(result
        .changes
        .iter()
        .all(|change| change.kind == ChangeType::Rename));
}

#[test]
fn different_paths_report_a_file_rename_and_a_symbol_move() {
    let body = ["a", "+", "b", "*", "2", ";"];
    let old = unit("src/a.ts", vec![symbol("src/a.ts", "alpha", &body, 1)]);
    let new = unit("src/b.ts", vec![symbol("src/b.ts", "alpha", &body, 1)]);

    let result = diff_units(&old, &new, &Options::default());
    assert_eq!(result.file_changes.len(), 1, "{:?}", result.file_changes);
    assert_eq!(result.file_changes[0].kind, FileChangeType::Rename);
    assert_eq!(result.file_changes[0].old_path.as_deref(), Some("src/a.ts"));
    assert_eq!(result.file_changes[0].new_path.as_deref(), Some("src/b.ts"));
    // An unchanged symbol that moved with its file collapses into the file
    // change instead of being reported twice.
    assert!(result.changes.is_empty(), "{:?}", result.changes);
}

#[test]
fn output_is_deterministic_across_runs() {
    let old = unit(
        "src/a.ts",
        vec![
            symbol("src/a.ts", "alpha", &["a", "+", "1", "*", "2", ";"], 1),
            symbol("src/a.ts", "beta", &["b", "-", "2", "*", "3", ";"], 5),
            symbol("src/a.ts", "gamma", &["c", "/", "3", "*", "4", ";"], 9),
        ],
    );
    let new = unit(
        "src/a.ts",
        vec![
            symbol("src/a.ts", "beta", &["b", "-", "2", "*", "3", ";"], 1),
            symbol("src/a.ts", "gamma", &["c", "/", "3", "*", "4", ";"], 5),
            symbol("src/a.ts", "alpha", &["a", "+", "1", "*", "2", ";"], 9),
        ],
    );

    let first =
        serde_json::to_string(&diff_units(&old, &new, &Options::default()).changes).unwrap();
    for _ in 0..25 {
        let next =
            serde_json::to_string(&diff_units(&old, &new, &Options::default()).changes).unwrap();
        assert_eq!(first, next);
    }
}

#[test]
fn rename_inside_a_moved_file_still_matches() {
    // A tiny body with a dissimilar name only matches because the whole-file
    // move makes the two paths the same logical file.
    let old = unit(
        "src/old.ts",
        vec![symbol("src/old.ts", "fetch", &["id", ";"], 1)],
    );
    let new = unit(
        "src/new.ts",
        vec![symbol("src/new.ts", "get", &["id", ";"], 1)],
    );

    let result = diff_units(&old, &new, &Options::default());
    assert_eq!(result.file_changes.len(), 1, "{:?}", result.file_changes);
    assert_eq!(result.changes.len(), 1, "{:?}", result.changes);
    assert_eq!(result.changes[0].kind, ChangeType::Rename);
    assert_eq!(
        result.changes[0].old.as_ref().unwrap().qualified_name,
        "fetch"
    );
    assert_eq!(
        result.changes[0].new.as_ref().unwrap().qualified_name,
        "get"
    );
}
