//! Control-node extraction and identity policy for the TypeScript family.
//!
//! These tests are intentionally about ambiguous cases: identical conditions,
//! insertion above, movement, branch membership and unsupported languages.

use std::collections::HashMap;

use sd_core::diff_units;
use sd_core::model::{ControlKind, ControlNode, FileUnit, Language};
use sd_core::schema::{ChangeType, ControlChange, Options};

fn ts(path: &str, source: &str) -> FileUnit {
    sd_lang::parse(Language::TypeScript, path, source)
}

fn diff(old: &str, new: &str) -> Vec<ControlChange> {
    let old = ts("src/retry.ts", old);
    let new = ts("src/retry.ts", new);
    diff_units(&old, &new, &Options::default()).control_changes
}

fn nodes<'a>(unit: &'a FileUnit, expression: &str) -> Vec<&'a ControlNode> {
    unit.control_nodes
        .iter()
        .filter(|node| node.expression == expression)
        .collect()
}

fn only(changes: &[ControlChange], kind: ChangeType) -> &ControlChange {
    let matching: Vec<&ControlChange> = changes
        .iter()
        .filter(|change| change.kind == kind)
        .collect();
    assert_eq!(matching.len(), 1, "expected one {kind:?}: {changes:#?}");
    matching[0]
}

#[test]
fn extracts_if_guard_loop_ternary_and_switch_arms() {
    let unit = ts(
        "src/retry.ts",
        r#"export function f(a: number, b: number) {
  if (a > 0) {
    if (b > 0) { return 1; }
  } else {
    return 2;
  }
  while (a > 0) { a = a - 1; }
  switch (a) {
    case 1: return 1;
    case 2: return 2;
    default: return 0;
  }
  if (a > 5) return 9;
  return a > 1 ? 3 : 4;
}
"#,
    );

    let kinds: Vec<ControlKind> = unit.control_nodes.iter().map(|node| node.kind).collect();
    assert!(kinds.contains(&ControlKind::If));
    assert!(kinds.contains(&ControlKind::Guard));
    assert!(kinds.contains(&ControlKind::Loop));
    assert!(kinds.contains(&ControlKind::Ternary));
    assert!(kinds.contains(&ControlKind::Switch));
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == ControlKind::SwitchArm)
            .count(),
        3
    );

    let inner = nodes(&unit, "b > 0");
    assert_eq!(inner.len(), 1);
    assert_eq!(inner[0].kind, ControlKind::Guard);
    assert_eq!(inner[0].branch_path, vec!["if:then".to_string()]);
    assert_eq!(inner[0].enclosing.as_deref(), Some("f"));

    let outer = nodes(&unit, "a > 0");
    assert!(outer.iter().any(|node| node.kind == ControlKind::If));
    assert!(outer
        .iter()
        .any(|node| node.kind == ControlKind::Loop && node.expression == "a > 0"));

    let ternary = nodes(&unit, "a > 1");
    assert_eq!(ternary.len(), 1);
    assert_eq!(ternary[0].kind, ControlKind::Ternary);

    let switch_arms: Vec<&ControlNode> = unit
        .control_nodes
        .iter()
        .filter(|node| node.kind == ControlKind::SwitchArm)
        .collect();
    let labels: Vec<&str> = switch_arms
        .iter()
        .filter_map(|node| node.label.as_deref())
        .collect();
    assert!(labels.contains(&"1"));
    assert!(labels.contains(&"2"));
    assert!(labels.contains(&"default"));
    assert!(switch_arms
        .iter()
        .all(|node| node.branch_path.len() == 1 && node.branch_path[0].starts_with("switch:")));

    let guard = nodes(&unit, "a > 5");
    assert_eq!(guard.len(), 1);
    assert_eq!(guard[0].kind, ControlKind::Guard);
}

#[test]
fn conditions_inside_nested_functions_reset_the_branch_path() {
    let unit = ts(
        "src/retry.ts",
        r#"export function outer(a: number) {
  if (a > 0) {
    const inner = (b: number) => (b > 1 ? 1 : 0);
    return inner(a);
  }
  return 0;
}
"#,
    );
    let nested = nodes(&unit, "b > 1");
    assert_eq!(nested.len(), 1);
    assert!(
        nested[0].branch_path.is_empty(),
        "a nested function starts a new branch scope: {:?}",
        nested[0].branch_path
    );
}

#[test]
fn unsupported_languages_extract_no_conditions() {
    let old = sd_lang::parse(
        Language::Python,
        "src/retry.py",
        "def f(a):\n    if a > 0:\n        return 1\n    return 0\n",
    );
    let new = sd_lang::parse(
        Language::Python,
        "src/retry.py",
        "def f(a):\n    if a > 2:\n        return 1\n    return 0\n",
    );
    assert!(old.control_nodes.is_empty());
    assert!(new.control_nodes.is_empty());
    assert!(diff_units(&old, &new, &Options::default())
        .control_changes
        .is_empty());
    assert!(!Language::Python.extracts_control_nodes());
    assert!(Language::TypeScript.extracts_control_nodes());
    assert!(Language::JavaScript.extracts_control_nodes());
    assert!(Language::Tsx.extracts_control_nodes());
}

#[test]
fn an_in_place_expression_change_is_a_modify_linking_old_and_new_ids() {
    let old = ts(
        "src/retry.ts",
        "export function f(a: number) {\n  if (a > 1) {\n    return 1;\n  } else {\n    return 2;\n  }\n}\n",
    );
    let new = ts(
        "src/retry.ts",
        "export function f(a: number) {\n  if (a > 2) {\n    return 1;\n  } else {\n    return 2;\n  }\n}\n",
    );
    let changes = diff_units(&old, &new, &Options::default()).control_changes;
    assert_eq!(changes.len(), 1, "{changes:#?}");
    let change = &changes[0];
    assert_eq!(change.kind, ChangeType::Modify);
    assert_eq!(change.control_kind, ControlKind::If);
    assert_eq!(change.old.as_ref().unwrap().expression, "a > 1");
    assert_eq!(change.new.as_ref().unwrap().expression, "a > 2");
    assert_ne!(
        change.old.as_ref().unwrap().id,
        change.new.as_ref().unwrap().id
    );
    assert!(change
        .evidence
        .iter()
        .any(|token| token == "expression_changed"));
}

#[test]
fn inserting_a_condition_above_does_not_relabel_later_conditions() {
    let old_source = "export function f(a: number, b: number) {\n  if (a > 1) {\n    return 1;\n  } else {\n    return 0;\n  }\n  if (b > 2) {\n    return 2;\n  } else {\n    return 0;\n  }\n}\n";
    let new_source = "export function f(a: number, b: number) {\n  if (a > 0) {\n    return 0;\n  } else {\n    return 0;\n  }\n  if (a > 1) {\n    return 1;\n  } else {\n    return 0;\n  }\n  if (b > 2) {\n    return 2;\n  } else {\n    return 0;\n  }\n}\n";
    let old = ts("src/retry.ts", old_source);
    let new = ts("src/retry.ts", new_source);
    let changes = diff_units(&old, &new, &Options::default()).control_changes;
    let added = only(&changes, ChangeType::Add);
    assert_eq!(added.new.as_ref().unwrap().expression, "a > 0");
    assert!(changes.iter().all(|change| change.kind == ChangeType::Add));

    // Unchanged conditions keep the same content-addressed ids.
    for expression in ["a > 1", "b > 2"] {
        let old_nodes = nodes(&old, expression);
        let new_nodes = nodes(&new, expression);
        assert_eq!(old_nodes.len(), 1);
        assert_eq!(new_nodes.len(), 1);
        assert_eq!(old_nodes[0].id, new_nodes[0].id, "{expression}");
    }
}

#[test]
fn inserting_an_identical_condition_is_marked_ambiguous() {
    let old = "export function f(a: number) {\n  if (a > 0) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\n";
    let new = "export function f(a: number) {\n  if (a > 0) {\n    return 0;\n  } else {\n    return 0;\n  }\n  if (a > 0) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\n";
    let changes = diff(old, new);
    assert_eq!(changes.len(), 1, "{changes:#?}");
    let change = &changes[0];
    assert_eq!(change.kind, ChangeType::Add);
    assert_eq!(
        change
            .attributes
            .get("ambiguous")
            .and_then(|value| value.as_bool()),
        Some(true)
    );
    assert_eq!(
        change
            .attributes
            .get("ambiguous_reason")
            .and_then(|value| value.as_str()),
        Some("duplicate_signature")
    );
    assert!(change
        .evidence
        .iter()
        .any(|token| token == "ambiguous_candidates"));
}

#[test]
fn identical_conditions_in_different_branches_stay_distinct() {
    let old_source = "export function f(a: number, x: number) {\n  if (a > 0) {\n    if (x > 0) {\n      return 1;\n    } else {\n      return 2;\n    }\n  } else {\n    if (x > 0) {\n      return 3;\n    } else {\n      return 4;\n    }\n  }\n  return 0;\n}\n";
    let new_source = "export function f(a: number, x: number) {\n  if (a > 0) {\n    if (x > 1) {\n      return 1;\n    } else {\n      return 2;\n    }\n  } else {\n    if (x > 0) {\n      return 3;\n    } else {\n      return 4;\n    }\n  }\n  return 0;\n}\n";
    let old = ts("src/retry.ts", old_source);
    let new = ts("src/retry.ts", new_source);
    let identical = nodes(&old, "x > 0");
    assert_eq!(identical.len(), 2);
    assert_ne!(identical[0].id, identical[1].id);
    assert_ne!(identical[0].branch_path, identical[1].branch_path);

    let changes = diff_units(&old, &new, &Options::default()).control_changes;
    assert_eq!(changes.len(), 1, "{changes:#?}");
    let change = &changes[0];
    assert_eq!(change.kind, ChangeType::Modify);
    assert_eq!(change.control_kind, ControlKind::If);
    assert_eq!(change.new.as_ref().unwrap().expression, "x > 1");
    assert_eq!(
        change.new.as_ref().unwrap().branch_path,
        vec!["if:then".to_string()]
    );
}

#[test]
fn a_condition_moved_between_functions_is_a_move() {
    let old = ts(
        "src/retry.ts",
        "export function f(a: number) {\n  if (a > 0) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\nexport function g(a: number) {\n  return a;\n}\n",
    );
    let new = ts(
        "src/retry.ts",
        "export function f(a: number) {\n  return a;\n}\nexport function g(a: number) {\n  if (a > 0) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\n",
    );
    let changes = diff_units(&old, &new, &Options::default()).control_changes;
    let change = only(&changes, ChangeType::Move);
    assert_eq!(change.old.as_ref().unwrap().enclosing.as_deref(), Some("f"));
    assert_eq!(change.new.as_ref().unwrap().enclosing.as_deref(), Some("g"));
    assert!(change
        .evidence
        .iter()
        .any(|token| token == "different_scope"));
}

#[test]
fn a_condition_moved_between_files_is_a_move() {
    let old = ts(
        "src/old.ts",
        "export function f(a: number) {\n  if (a > 0) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\n",
    );
    let new = ts(
        "src/new.ts",
        "export function f(a: number) {\n  if (a > 0) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\n",
    );
    let changes =
        sd_core::diff_control_nodes(&old.control_nodes, &new.control_nodes, &HashMap::new());
    let change = only(&changes, ChangeType::Move);
    assert_eq!(change.old.as_ref().unwrap().file, "src/old.ts");
    assert_eq!(change.new.as_ref().unwrap().file, "src/new.ts");
    assert!(change
        .evidence
        .iter()
        .any(|token| token == "different_file"));
}

#[test]
fn a_moved_and_changed_condition_is_not_guessed_as_a_move() {
    let old = ts(
        "src/retry.ts",
        "export function f(a: number) {\n  if (a > 0) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\nexport function g(a: number) {\n  return a;\n}\n",
    );
    let new = ts(
        "src/retry.ts",
        "export function f(a: number) {\n  return a;\n}\nexport function g(a: number) {\n  if (a > 2) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\n",
    );
    let changes = diff_units(&old, &new, &Options::default()).control_changes;
    assert!(changes.iter().all(|change| change.kind != ChangeType::Move));
    assert!(changes
        .iter()
        .any(|change| change.kind == ChangeType::Remove));
    assert!(changes.iter().any(|change| change.kind == ChangeType::Add));
}

#[test]
fn duplicate_move_candidates_are_ambiguous_remove_add() {
    let old = ts(
        "src/retry.ts",
        "export function f(a: number) {\n  if (a > 0) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\nexport function g(a: number) {\n  if (a > 0) {\n    return 2;\n  } else {\n    return 0;\n  }\n}\n",
    );
    let new = ts(
        "src/retry.ts",
        "export function h(a: number) {\n  if (a > 0) {\n    return 3;\n  } else {\n    return 0;\n  }\n}\nexport function i(a: number) {\n  if (a > 0) {\n    return 4;\n  } else {\n    return 0;\n  }\n}\n",
    );
    let changes = diff_units(&old, &new, &Options::default()).control_changes;
    assert!(changes.iter().all(|change| change.kind != ChangeType::Move));
    assert_eq!(
        changes
            .iter()
            .filter(|change| change.kind == ChangeType::Remove)
            .count(),
        2
    );
    assert_eq!(
        changes
            .iter()
            .filter(|change| change.kind == ChangeType::Add)
            .count(),
        2
    );
    for change in &changes {
        assert_eq!(
            change
                .attributes
                .get("ambiguous_reason")
                .and_then(|value| value.as_str()),
            Some("multiple_move_candidates")
        );
        assert!(change
            .evidence
            .iter()
            .any(|token| token == "ambiguous_candidates"));
    }
}

#[test]
fn a_switch_arm_label_change_is_an_arm_modify() {
    let old = "export function f(kind: string) {\n  switch (kind) {\n    case \"a\": return 1;\n    case \"b\": return 2;\n    default: return 0;\n  }\n}\n";
    let new = "export function f(kind: string) {\n  switch (kind) {\n    case \"a\": return 1;\n    case \"c\": return 2;\n    default: return 0;\n  }\n}\n";
    let changes = diff(old, new);
    assert_eq!(changes.len(), 1, "{changes:#?}");
    let change = &changes[0];
    assert_eq!(change.kind, ChangeType::Modify);
    assert_eq!(change.control_kind, ControlKind::SwitchArm);
    assert_eq!(change.old.as_ref().unwrap().label.as_deref(), Some("\"b\""));
    assert_eq!(change.new.as_ref().unwrap().label.as_deref(), Some("\"c\""));
    assert!(change.evidence.iter().any(|token| token == "label_changed"));
}

#[test]
fn loop_and_ternary_conditions_modify_by_expression() {
    let old = "export function f(a: number) {\n  while (a > 0) { a = a - 1; }\n  return a > 1 ? a : 0;\n}\n";
    let new = "export function f(a: number) {\n  while (a > 2) { a = a - 1; }\n  return a > 2 ? a : 0;\n}\n";
    let changes = diff(old, new);
    assert_eq!(changes.len(), 2, "{changes:#?}");
    assert!(changes
        .iter()
        .any(|change| change.control_kind == ControlKind::Loop
            && change.old.as_ref().unwrap().expression == "a > 0"
            && change.new.as_ref().unwrap().expression == "a > 2"));
    assert!(changes
        .iter()
        .any(|change| change.control_kind == ControlKind::Ternary
            && change.old.as_ref().unwrap().expression == "a > 1"
            && change.new.as_ref().unwrap().expression == "a > 2"));
}

#[test]
fn a_removed_condition_is_reported_as_a_remove() {
    let old = "export function f(a: number) {\n  if (a > 0) {\n    return 1;\n  } else {\n    return 0;\n  }\n}\n";
    let new = "export function f(a: number) {\n  return 0;\n}\n";
    let changes = diff(old, new);
    let change = only(&changes, ChangeType::Remove);
    assert_eq!(change.control_kind, ControlKind::If);
    assert_eq!(change.old.as_ref().unwrap().expression, "a > 0");
    assert!(change.new.is_none());
}
