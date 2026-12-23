//! Matching for runtime control nodes.
//!
//! Control nodes are matched inside their scope (file, enclosing declaration,
//! container, branch path and kind family). The policy is deliberately
//! conservative:
//!
//! 1. An unchanged expression anchors the scope.
//! 2. Residual old/new nodes in the same scope are aligned with a cost-based
//!    sequence alignment. An in-place expression change is a `modify`; a
//!    whole insertion or removal is a gap.
//! 3. Unequal residual segments become remove + add unless the sequence
//!    alignment finds a unique same-family pair. Nothing is guessed from a
//!    text-similarity score.
//! 4. A unique expression that disappears from one scope and appears in another
//!    is a `move`. Multiple candidates are left as remove + add and marked
//!    ambiguous.
//! 5. A gap whose signature still occurs on the other side (for example,
//!    inserting a second identical condition next to an existing one) is marked
//!    ambiguous, because the extractor cannot know which occurrence is new.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{json, Value};

use crate::hash::short_hash_hex;
use crate::model::{ControlKind, ControlNode, Language, ParseQuality};
use crate::schema::{ChangeType, ConfidenceBucket, ControlChange, ControlLocation};

const GAP_COST: u32 = 10;
const SAME_KIND_LABEL_SUB_COST: u32 = 12;
const OTHER_SUB_COST: u32 = 14;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct GroupKey {
    file: String,
    enclosing: Option<String>,
    container: Option<String>,
    branch_path: Vec<String>,
    family: &'static str,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct MoveSignature {
    language: Language,
    kind: ControlKind,
    label: Option<String>,
    expression_hash: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Keep(usize, usize),
    Substitute(usize, usize),
    Delete(usize),
    Insert(usize),
}

fn logical_file(node: &ControlNode, file_moves: &HashMap<String, String>) -> String {
    file_moves
        .get(&node.file)
        .cloned()
        .unwrap_or_else(|| node.file.clone())
}

fn group_key(node: &ControlNode, file_moves: &HashMap<String, String>) -> GroupKey {
    GroupKey {
        file: logical_file(node, file_moves),
        enclosing: node.enclosing.clone(),
        container: node.container.clone(),
        branch_path: node.branch_path.clone(),
        family: node.kind.family(),
    }
}

fn move_signature(node: &ControlNode) -> MoveSignature {
    MoveSignature {
        language: node.language,
        kind: node.kind,
        label: node.label.clone(),
        expression_hash: node.expression_hash,
    }
}

fn node_order(node: &ControlNode) -> (u32, u32, u32, u32, &'static str, Option<&str>, &str) {
    (
        node.range.start_line,
        node.range.start_column,
        node.range.end_line,
        node.range.end_column,
        node.kind.as_str(),
        node.label.as_deref(),
        node.expression.as_str(),
    )
}

fn groups(
    nodes: &[ControlNode],
    file_moves: &HashMap<String, String>,
) -> BTreeMap<GroupKey, Vec<usize>> {
    let mut out: BTreeMap<GroupKey, Vec<usize>> = BTreeMap::new();
    for (index, node) in nodes.iter().enumerate() {
        out.entry(group_key(node, file_moves))
            .or_default()
            .push(index);
    }
    for indexes in out.values_mut() {
        indexes.sort_by(|left, right| node_order(&nodes[*left]).cmp(&node_order(&nodes[*right])));
    }
    out
}

fn substitution_cost(old: &ControlNode, new: &ControlNode) -> u32 {
    if old.kind == new.kind && old.label == new.label && old.expression_hash == new.expression_hash
    {
        0
    } else if old.kind == new.kind && old.label == new.label {
        SAME_KIND_LABEL_SUB_COST
    } else {
        OTHER_SUB_COST
    }
}

fn align(
    old: &[ControlNode],
    new: &[ControlNode],
    old_indexes: &[usize],
    new_indexes: &[usize],
) -> Vec<Op> {
    let rows = old_indexes.len();
    let cols = new_indexes.len();
    let mut dp = vec![vec![0u32; cols + 1]; rows + 1];
    for (row, values) in dp.iter_mut().enumerate() {
        values[0] = row as u32 * GAP_COST;
    }
    for (col, value) in dp[0].iter_mut().enumerate() {
        *value = col as u32 * GAP_COST;
    }
    for row in 1..=rows {
        for col in 1..=cols {
            let old_node = &old[old_indexes[row - 1]];
            let new_node = &new[new_indexes[col - 1]];
            let diagonal = dp[row - 1][col - 1] + substitution_cost(old_node, new_node);
            let delete = dp[row - 1][col] + GAP_COST;
            let insert = dp[row][col - 1] + GAP_COST;
            dp[row][col] = diagonal.min(delete).min(insert);
        }
    }

    let mut ops = Vec::new();
    let mut row = rows;
    let mut col = cols;
    while row > 0 || col > 0 {
        if row > 0 && col > 0 {
            let old_node = &old[old_indexes[row - 1]];
            let new_node = &new[new_indexes[col - 1]];
            let cost = substitution_cost(old_node, new_node);
            if dp[row][col] == dp[row - 1][col - 1] + cost {
                let op = if cost == 0 {
                    Op::Keep(old_indexes[row - 1], new_indexes[col - 1])
                } else {
                    Op::Substitute(old_indexes[row - 1], new_indexes[col - 1])
                };
                ops.push(op);
                row -= 1;
                col -= 1;
                continue;
            }
        }
        if row > 0 && dp[row][col] == dp[row - 1][col] + GAP_COST {
            ops.push(Op::Delete(old_indexes[row - 1]));
            row -= 1;
            continue;
        }
        if col > 0 && dp[row][col] == dp[row][col - 1] + GAP_COST {
            ops.push(Op::Insert(new_indexes[col - 1]));
            col -= 1;
            continue;
        }
        break;
    }
    ops.reverse();
    ops
}

fn control_location(node: &ControlNode) -> ControlLocation {
    ControlLocation {
        file: node.file.clone(),
        id: node.id.clone(),
        kind: node.kind,
        expression: node.expression.clone(),
        expression_hash: node.expression_hash_hex(),
        enclosing: node.enclosing.clone(),
        container: node.container.clone(),
        range: node.range,
        branch_path: node.branch_path.clone(),
        label: node.label.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
fn make_change(
    kind: ChangeType,
    old: Option<&ControlNode>,
    new: Option<&ControlNode>,
    mut confidence: f64,
    mut evidence: Vec<String>,
    attributes: BTreeMap<String, Value>,
) -> ControlChange {
    let primary = new.or(old).expect("a control change needs a side");
    if old.is_some_and(|node| node.parse_quality == ParseQuality::Degraded)
        || new.is_some_and(|node| node.parse_quality == ParseQuality::Degraded)
    {
        if !evidence.iter().any(|token| token == "parse_degraded") {
            evidence.push("parse_degraded".to_string());
        }
        confidence = confidence.min(0.69);
    }
    let old_id = old.map(|node| node.id.as_str()).unwrap_or("");
    let new_id = new.map(|node| node.id.as_str()).unwrap_or("");
    let id = format!(
        "cctl_{}",
        short_hash_hex(&format!("{}:{old_id}:{new_id}", kind.as_str()))
    );
    ControlChange {
        id,
        kind,
        control_kind: primary.kind,
        language: primary.language,
        expression: primary.expression.clone(),
        old: old.map(control_location),
        new: new.map(control_location),
        confidence,
        confidence_bucket: Some(ConfidenceBucket::from_score(confidence)),
        evidence,
        attributes,
    }
}

fn mark_ambiguous(attributes: &mut BTreeMap<String, Value>, reason: &str) {
    attributes.insert("ambiguous".to_string(), Value::Bool(true));
    attributes.insert("ambiguous_reason".to_string(), json!(reason));
}

fn unique_tokens(tokens: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for token in tokens {
        if seen.insert(token.clone()) {
            out.push(token);
        }
    }
    out
}

/// Produce condition deltas between two parsed sides.
pub fn diff_control_nodes(
    old: &[ControlNode],
    new: &[ControlNode],
    file_moves: &HashMap<String, String>,
) -> Vec<ControlChange> {
    let old_groups = groups(old, file_moves);
    let new_groups = groups(new, file_moves);
    let mut keys: BTreeSet<GroupKey> = BTreeSet::new();
    keys.extend(old_groups.keys().cloned());
    keys.extend(new_groups.keys().cloned());

    let mut old_matched = vec![false; old.len()];
    let mut new_matched = vec![false; new.len()];
    let mut old_ambiguous = vec![false; old.len()];
    let mut new_ambiguous = vec![false; new.len()];
    let mut changes: Vec<ControlChange> = Vec::new();

    for key in keys {
        let old_indexes = old_groups.get(&key).cloned().unwrap_or_default();
        let new_indexes = new_groups.get(&key).cloned().unwrap_or_default();
        if old_indexes.is_empty() && new_indexes.is_empty() {
            continue;
        }
        // Signatures seen on both sides make a gap ambiguous: inserting or
        // removing one of several identical conditions cannot be attributed to
        // a specific occurrence.
        let old_signatures: HashMap<MoveSignature, usize> = {
            let mut counts = HashMap::new();
            for index in &old_indexes {
                *counts.entry(move_signature(&old[*index])).or_insert(0) += 1;
            }
            counts
        };
        let new_signatures: HashMap<MoveSignature, usize> = {
            let mut counts = HashMap::new();
            for index in &new_indexes {
                *counts.entry(move_signature(&new[*index])).or_insert(0) += 1;
            }
            counts
        };

        for op in align(old, new, &old_indexes, &new_indexes) {
            match op {
                Op::Keep(old_index, new_index) => {
                    old_matched[old_index] = true;
                    new_matched[new_index] = true;
                }
                Op::Substitute(old_index, new_index) => {
                    old_matched[old_index] = true;
                    new_matched[new_index] = true;
                    let old_node = &old[old_index];
                    let new_node = &new[new_index];
                    let mut evidence =
                        vec!["control_modified".to_string(), "same_scope".to_string()];
                    if old_node.expression_hash != new_node.expression_hash {
                        evidence.push("expression_changed".to_string());
                    }
                    if old_node.kind != new_node.kind {
                        evidence.push("control_kind_changed".to_string());
                    }
                    if old_node.label != new_node.label {
                        evidence.push("label_changed".to_string());
                    }
                    let confidence =
                        if old_node.kind == new_node.kind && old_node.label == new_node.label {
                            0.90
                        } else {
                            0.80
                        };
                    changes.push(make_change(
                        ChangeType::Modify,
                        Some(old_node),
                        Some(new_node),
                        confidence,
                        unique_tokens(evidence),
                        BTreeMap::new(),
                    ));
                }
                Op::Delete(old_index) => {
                    let node = &old[old_index];
                    let signature = move_signature(node);
                    if old_signatures.contains_key(&signature)
                        && new_signatures.contains_key(&signature)
                    {
                        old_ambiguous[old_index] = true;
                    }
                }
                Op::Insert(new_index) => {
                    let node = &new[new_index];
                    let signature = move_signature(node);
                    if old_signatures.contains_key(&signature)
                        && new_signatures.contains_key(&signature)
                    {
                        new_ambiguous[new_index] = true;
                    }
                }
            }
        }
    }

    // A unique same-expression node that disappears from one scope and appears
    // in another is a move. Duplicate candidates are never paired by guesswork.
    let mut old_by_signature: HashMap<MoveSignature, Vec<usize>> = HashMap::new();
    let mut new_by_signature: HashMap<MoveSignature, Vec<usize>> = HashMap::new();
    for (index, node) in old.iter().enumerate() {
        if !old_matched[index] && !old_ambiguous[index] {
            old_by_signature
                .entry(move_signature(node))
                .or_default()
                .push(index);
        }
    }
    for (index, node) in new.iter().enumerate() {
        if !new_matched[index] && !new_ambiguous[index] {
            new_by_signature
                .entry(move_signature(node))
                .or_default()
                .push(index);
        }
    }
    let mut ambiguous_old_moves = vec![false; old.len()];
    let mut ambiguous_new_moves = vec![false; new.len()];
    for (signature, old_candidates) in &old_by_signature {
        let Some(new_candidates) = new_by_signature.get(signature) else {
            continue;
        };
        if old_candidates.len() == 1 && new_candidates.len() == 1 {
            let old_index = old_candidates[0];
            let new_index = new_candidates[0];
            let old_node = &old[old_index];
            let new_node = &new[new_index];
            // Same scope should have been aligned above. Never call that a move.
            if group_key(old_node, file_moves) == group_key(new_node, file_moves) {
                continue;
            }
            old_matched[old_index] = true;
            new_matched[new_index] = true;
            let mut evidence = vec!["control_moved".to_string(), "same_expression".to_string()];
            if old_node.file != new_node.file {
                evidence.push("different_file".to_string());
            } else if old_node.enclosing != new_node.enclosing
                || old_node.container != new_node.container
            {
                evidence.push("different_scope".to_string());
            } else if old_node.branch_path != new_node.branch_path {
                evidence.push("different_branch".to_string());
            } else {
                evidence.push("different_scope".to_string());
            }
            changes.push(make_change(
                ChangeType::Move,
                Some(old_node),
                Some(new_node),
                0.85,
                unique_tokens(evidence),
                BTreeMap::new(),
            ));
        } else {
            for index in old_candidates {
                ambiguous_old_moves[*index] = true;
            }
            for index in new_candidates {
                ambiguous_new_moves[*index] = true;
            }
        }
    }

    for (index, node) in old.iter().enumerate() {
        if old_matched[index] {
            continue;
        }
        let ambiguous = old_ambiguous[index] || ambiguous_old_moves[index];
        let mut attributes = BTreeMap::new();
        let mut evidence = vec!["removed_control".to_string()];
        if ambiguous {
            mark_ambiguous(
                &mut attributes,
                if old_ambiguous[index] {
                    "duplicate_signature"
                } else {
                    "multiple_move_candidates"
                },
            );
            evidence.push("ambiguous_candidates".to_string());
        }
        changes.push(make_change(
            ChangeType::Remove,
            Some(node),
            None,
            if ambiguous { 0.6 } else { 0.99 },
            unique_tokens(evidence),
            attributes,
        ));
    }
    for (index, node) in new.iter().enumerate() {
        if new_matched[index] {
            continue;
        }
        let ambiguous = new_ambiguous[index] || ambiguous_new_moves[index];
        let mut attributes = BTreeMap::new();
        let mut evidence = vec!["new_control".to_string()];
        if ambiguous {
            mark_ambiguous(
                &mut attributes,
                if new_ambiguous[index] {
                    "duplicate_signature"
                } else {
                    "multiple_move_candidates"
                },
            );
            evidence.push("ambiguous_candidates".to_string());
        }
        changes.push(make_change(
            ChangeType::Add,
            None,
            Some(node),
            if ambiguous { 0.6 } else { 0.99 },
            unique_tokens(evidence),
            attributes,
        ));
    }

    changes.sort_by(|left, right| change_order_key(left).cmp(&change_order_key(right)));
    changes
}

fn change_order_key(change: &ControlChange) -> (&str, u32, u32, &'static str, &str, &str, &str) {
    let location = change.new.as_ref().or(change.old.as_ref());
    (
        location
            .map(|location| location.file.as_str())
            .unwrap_or(""),
        location
            .map(|location| location.range.start_line)
            .unwrap_or(0),
        location
            .map(|location| location.range.start_column)
            .unwrap_or(0),
        change.kind.as_str(),
        change.expression.as_str(),
        change.control_kind.as_str(),
        change.id.as_str(),
    )
}
