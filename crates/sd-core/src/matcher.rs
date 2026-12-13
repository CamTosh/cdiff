use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{json, Value};

use crate::hash::{hash_tokens, jaccard_sorted, name_similarity};
use crate::model::{FileUnit, ParseQuality, Symbol, SymbolKind, Token};
use crate::schema::{
    Change, ChangeType, ConfidenceBucket, FileChange, FileChangeType, Location, Options,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum MatchStage {
    Identity,
    SameQualifiedName,
    ExactBody,
    SameFileSignature,
    ParentMapped,
    Fuzzy,
}

#[derive(Clone, Debug)]
struct Pair {
    old_idx: usize,
    new_idx: usize,
    stage: MatchStage,
    score: f64,
    ambiguous: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MatchContext {
    /// old path -> new path for files moved/renamed as a whole.
    pub file_moves: HashMap<String, String>,
    pub file_changes: Vec<FileChange>,
    pub degraded_files: HashSet<String>,
}

impl MatchContext {
    pub fn add_file_move(&mut self, old_path: &str, new_path: &str, confidence: f64) {
        if old_path == new_path {
            return;
        }
        let kind = file_move_type(old_path, new_path);
        self.file_moves
            .insert(old_path.to_string(), new_path.to_string());
        self.file_changes.push(FileChange {
            kind,
            old_path: Some(old_path.to_string()),
            new_path: Some(new_path.to_string()),
            confidence,
            attributes: BTreeMap::new(),
        });
    }
}

#[derive(Clone, Debug, Default)]
pub struct MatcherResult {
    pub changes: Vec<Change>,
    pub file_changes: Vec<FileChange>,
}

pub fn diff_units(old: &FileUnit, new: &FileUnit, options: &Options) -> MatcherResult {
    let mut context = MatchContext::default();
    if old.parse_quality == ParseQuality::Degraded {
        context.degraded_files.insert(old.path.clone());
    }
    if new.parse_quality == ParseQuality::Degraded {
        context.degraded_files.insert(new.path.clone());
    }
    if old.path != new.path && !old.path.is_empty() && !new.path.is_empty() {
        context.add_file_move(&old.path, &new.path, 1.0);
    }
    diff_symbols(&old.symbols, &new.symbols, options, &context)
}

pub fn diff_symbols(
    old_symbols: &[Symbol],
    new_symbols: &[Symbol],
    options: &Options,
    context: &MatchContext,
) -> MatcherResult {
    let mut pairs = Vec::new();
    let mut old_used = vec![false; old_symbols.len()];
    let mut new_used = vec![false; new_symbols.len()];

    match_identity(
        old_symbols,
        new_symbols,
        &mut pairs,
        &mut old_used,
        &mut new_used,
    );
    match_same_qualified_name(
        old_symbols,
        new_symbols,
        &mut pairs,
        &mut old_used,
        &mut new_used,
    );
    match_exact_body(
        old_symbols,
        new_symbols,
        &mut pairs,
        &mut old_used,
        &mut new_used,
    );
    match_same_file_signature(
        old_symbols,
        new_symbols,
        &mut pairs,
        &mut old_used,
        &mut new_used,
    );
    match_fuzzy(
        old_symbols,
        new_symbols,
        options,
        context,
        &mut pairs,
        &mut old_used,
        &mut new_used,
    );
    let parent_map = build_parent_move_map(old_symbols, new_symbols, &pairs);
    match_children_of_moved_parents(
        old_symbols,
        new_symbols,
        &parent_map,
        &mut pairs,
        &mut old_used,
        &mut new_used,
    );

    let rename_map = build_rename_map(old_symbols, new_symbols, &pairs);
    let parent_move_map = build_parent_move_map(old_symbols, new_symbols, &pairs);

    let mut result = MatcherResult {
        changes: Vec::new(),
        file_changes: context.file_changes.clone(),
    };

    for pair in &pairs {
        let old_sym = &old_symbols[pair.old_idx];
        let new_sym = &new_symbols[pair.new_idx];

        let (body_changed, references_propagated) =
            body_change_status(old_sym, new_sym, &rename_map);
        let (sig_changed, signature_propagated) =
            signature_change_status(old_sym, new_sym, &rename_map);
        let mut evidence = base_evidence(old_sym, new_sym, pair, body_changed, sig_changed);
        if references_propagated {
            push_once(&mut evidence, "references_propagated");
        }
        if signature_propagated {
            push_once(&mut evidence, "signature_propagated");
        }

        let name_changed = old_sym.name != new_sym.name;
        let parent_changed = old_sym.parent != new_sym.parent;
        let file_changed = old_sym.file != new_sym.file;
        let moved_with_file = context
            .file_moves
            .get(&old_sym.file)
            .map(|new_path| new_path == &new_sym.file)
            .unwrap_or(false);
        let moved_with_parent = parent_changed
            && parent_move_map
                .get(old_sym.parent.as_deref().unwrap_or(""))
                .map(|new_parent| Some(new_parent.as_str()) == new_sym.parent.as_deref())
                .unwrap_or(false);

        // A pure file move or a parent move explains the container change.
        // The symbol itself is not a move; if its body changed, it is a
        // modify attached to the moved container.
        let only_file_move = moved_with_file && !parent_changed;
        if only_file_move || moved_with_parent {
            if !sig_changed && !body_changed && !name_changed {
                continue;
            }
            let change_type = if name_changed && !sig_changed && !body_changed {
                ChangeType::Rename
            } else {
                ChangeType::Modify
            };
            let mut attributes = BTreeMap::new();
            if moved_with_file {
                attributes.insert("moved_with_file".to_string(), Value::Bool(true));
            }
            if moved_with_parent {
                attributes.insert("moved_with_parent".to_string(), Value::Bool(true));
            }
            if name_changed {
                attributes.insert(
                    "renamed_from".to_string(),
                    Value::String(old_sym.name.clone()),
                );
            }
            result.changes.push(build_change(
                change_type,
                old_sym,
                new_sym,
                sig_changed,
                body_changed,
                name_changed,
                evidence,
                confidence_for(pair, old_sym, new_sym),
                pair.ambiguous,
                attributes,
            ));
            continue;
        }

        let moved = file_changed || parent_changed;
        let change_type = match (moved, name_changed, sig_changed || body_changed) {
            (true, _, false) => Some(ChangeType::Move),
            (true, _, true) => Some(ChangeType::Move),
            (false, true, false) => Some(ChangeType::Rename),
            (false, true, true) => Some(ChangeType::Modify),
            (false, false, true) => Some(ChangeType::Modify),
            (false, false, false) => None,
        };

        let Some(change_type) = change_type else {
            continue;
        };

        let mut attributes = BTreeMap::new();
        if name_changed {
            attributes.insert(
                "renamed_from".to_string(),
                Value::String(old_sym.name.clone()),
            );
        }

        result.changes.push(build_change(
            change_type,
            old_sym,
            new_sym,
            sig_changed,
            body_changed,
            name_changed,
            evidence,
            confidence_for(pair, old_sym, new_sym),
            pair.ambiguous,
            attributes,
        ));
    }

    for (idx, sym) in old_symbols.iter().enumerate() {
        if old_used[idx] {
            continue;
        }
        result.changes.push(removed_change(sym));
    }
    for (idx, sym) in new_symbols.iter().enumerate() {
        if new_used[idx] {
            continue;
        }
        result.changes.push(added_change(sym));
    }

    cap_degraded(&mut result.changes, context);
    sort_changes(&mut result.changes);
    result
}

fn cap_degraded(changes: &mut [Change], context: &MatchContext) {
    if context.degraded_files.is_empty() {
        return;
    }
    for change in changes {
        let degraded = change
            .old
            .as_ref()
            .map(|location| context.degraded_files.contains(&location.file))
            .unwrap_or(false)
            || change
                .new
                .as_ref()
                .map(|location| context.degraded_files.contains(&location.file))
                .unwrap_or(false);
        if degraded {
            change.confidence = change.confidence.min(0.69);
            change.confidence_bucket = Some(ConfidenceBucket::from_score(change.confidence));
            push_once(&mut change.evidence, "parse_degraded");
        }
    }
}

fn match_identity(
    old: &[Symbol],
    new: &[Symbol],
    pairs: &mut Vec<Pair>,
    old_used: &mut [bool],
    new_used: &mut [bool],
) {
    let mut by_hash: HashMap<[u8; 32], Vec<usize>> = HashMap::new();
    for (idx, sym) in new.iter().enumerate() {
        by_hash.entry(sym.identity_hash).or_default().push(idx);
    }
    for (old_idx, old_sym) in old.iter().enumerate() {
        if old_used[old_idx] {
            continue;
        }
        let Some(candidates) = by_hash.get(&old_sym.identity_hash) else {
            continue;
        };
        if let Some(new_idx) = choose_candidate(old_sym, new, candidates, new_used) {
            pairs.push(Pair {
                old_idx,
                new_idx,
                stage: MatchStage::Identity,
                score: 1.0,
                ambiguous: false,
            });
            old_used[old_idx] = true;
            new_used[new_idx] = true;
        }
    }
}

fn match_same_qualified_name(
    old: &[Symbol],
    new: &[Symbol],
    pairs: &mut Vec<Pair>,
    old_used: &mut [bool],
    new_used: &mut [bool],
) {
    let mut by_name: HashMap<(SymbolKind, &str), Vec<usize>> = HashMap::new();
    for (idx, sym) in new.iter().enumerate() {
        by_name
            .entry((sym.kind, sym.qualified_name.as_str()))
            .or_default()
            .push(idx);
    }
    for (old_idx, old_sym) in old.iter().enumerate() {
        if old_used[old_idx] {
            continue;
        }
        let Some(candidates) = by_name.get(&(old_sym.kind, old_sym.qualified_name.as_str())) else {
            continue;
        };
        if let Some(new_idx) = choose_candidate(old_sym, new, candidates, new_used) {
            pairs.push(Pair {
                old_idx,
                new_idx,
                stage: MatchStage::SameQualifiedName,
                score: 0.95,
                ambiguous: false,
            });
            old_used[old_idx] = true;
            new_used[new_idx] = true;
        }
    }
}

fn match_exact_body(
    old: &[Symbol],
    new: &[Symbol],
    pairs: &mut Vec<Pair>,
    old_used: &mut [bool],
    new_used: &mut [bool],
) {
    let mut by_body: HashMap<[u8; 32], Vec<usize>> = HashMap::new();
    for (idx, sym) in new.iter().enumerate() {
        if new_used[idx] {
            continue;
        }
        by_body.entry(sym.body_hash).or_default().push(idx);
    }
    for (old_idx, old_sym) in old.iter().enumerate() {
        let min_body_tokens = if matches!(
            old_sym.kind,
            SymbolKind::Class
                | SymbolKind::Interface
                | SymbolKind::Struct
                | SymbolKind::Enum
                | SymbolKind::TypeAlias
                | SymbolKind::Module
        ) {
            1
        } else {
            6
        };
        if old_used[old_idx] || old_sym.body_tokens.len() < min_body_tokens {
            continue;
        }
        let Some(candidates) = by_body.get(&old_sym.body_hash) else {
            continue;
        };
        let viable: Vec<usize> = candidates
            .iter()
            .copied()
            .filter(|idx| !new_used[*idx])
            .filter(|idx| new[*idx].kind == old_sym.kind)
            .collect();
        let ambiguous = viable.len() > 1;
        let candidate = viable.iter().copied().max_by_key(|idx| {
            let sym = &new[*idx];
            let same_name = sym.name == old_sym.name;
            let same_scope = sym.parent == old_sym.parent;
            let same_file = sym.file == old_sym.file;
            (same_name, same_scope, same_file)
        });
        if let Some(new_idx) = candidate {
            let sym = &new[new_idx];
            let score = if sym.name == old_sym.name && sym.signature_hash == old_sym.signature_hash
            {
                0.99
            } else {
                0.97
            };
            pairs.push(Pair {
                old_idx,
                new_idx,
                stage: MatchStage::ExactBody,
                score,
                ambiguous,
            });
            old_used[old_idx] = true;
            new_used[new_idx] = true;
        }
    }
}

fn match_fuzzy(
    old: &[Symbol],
    new: &[Symbol],
    options: &Options,
    context: &MatchContext,
    pairs: &mut Vec<Pair>,
    old_used: &mut [bool],
    new_used: &mut [bool],
) {
    let mut index: HashMap<u64, Vec<usize>> = HashMap::new();
    for (idx, sym) in new.iter().enumerate() {
        if new_used[idx] {
            continue;
        }
        for shingle in &sym.shingles {
            index.entry(*shingle).or_default().push(idx);
        }
    }

    let mut edges: Vec<(f64, usize, usize)> = Vec::new();
    for (old_idx, old_sym) in old.iter().enumerate() {
        if old_used[old_idx] {
            continue;
        }
        let mut overlap: HashMap<usize, usize> = HashMap::new();
        for shingle in &old_sym.shingles {
            if let Some(candidates) = index.get(shingle) {
                for idx in candidates {
                    if new_used[*idx] || new[*idx].kind != old_sym.kind {
                        continue;
                    }
                    *overlap.entry(*idx).or_default() += 1;
                }
            }
        }
        for (new_idx, shared) in overlap {
            if shared == 0 {
                continue;
            }
            let new_sym = &new[new_idx];
            let size_ratio = size_ratio(old_sym, new_sym);
            if size_ratio < 0.35 {
                continue;
            }
            let body_sim = jaccard_sorted(&old_sym.shingles, &new_sym.shingles);
            if body_sim < 0.45 {
                continue;
            }
            let sig_sim = if old_sym.signature_hash == new_sym.signature_hash {
                1.0
            } else {
                0.5
            };
            let name_sim = name_similarity(&old_sym.name, &new_sym.name);
            let tiny_body = old_sym.body_tokens.len() < 6 || new_sym.body_tokens.len() < 6;
            // A known whole-file move makes the two paths the same logical
            // file, so a rename inside a renamed file still matches.
            let same_file = old_sym.file == new_sym.file
                || context
                    .file_moves
                    .get(&old_sym.file)
                    .map(|moved_to| moved_to == &new_sym.file)
                    .unwrap_or(false);
            let scoped =
                same_file || (old_sym.parent.is_some() && old_sym.parent == new_sym.parent);
            if tiny_body && !scoped && name_sim < 0.35 {
                continue;
            }
            let scope_sim = if same_file && old_sym.parent == new_sym.parent {
                1.0
            } else if same_file || old_sym.parent == new_sym.parent {
                0.6
            } else {
                0.2
            };
            let score = 0.65 * body_sim + 0.20 * sig_sim + 0.10 * name_sim + 0.05 * scope_sim;
            if score >= options.min_confidence {
                edges.push((score, old_idx, new_idx));
            }
        }
    }

    let mut per_old: HashMap<usize, Vec<(f64, usize)>> = HashMap::new();
    let mut per_new: HashMap<usize, Vec<(f64, usize)>> = HashMap::new();
    for &(score, old_idx, new_idx) in &edges {
        per_old.entry(old_idx).or_default().push((score, new_idx));
        per_new.entry(new_idx).or_default().push((score, old_idx));
    }
    let mut edges: Vec<(f64, usize, usize, bool)> = edges
        .into_iter()
        .map(|(score, old_idx, new_idx)| {
            let ambiguous_old = per_old[&old_idx].iter().any(|(other_score, other_new)| {
                *other_new != new_idx && *other_score >= score - 0.03
            });
            let ambiguous_new = per_new[&new_idx].iter().any(|(other_score, other_old)| {
                *other_old != old_idx && *other_score >= score - 0.03
            });
            (score, old_idx, new_idx, ambiguous_old || ambiguous_new)
        })
        .collect();

    edges.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| old[a.1].qualified_name.cmp(&old[b.1].qualified_name))
            .then_with(|| new[a.2].qualified_name.cmp(&new[b.2].qualified_name))
    });

    for (score, old_idx, new_idx, ambiguous) in edges {
        if old_used[old_idx] || new_used[new_idx] {
            continue;
        }
        pairs.push(Pair {
            old_idx,
            new_idx,
            stage: MatchStage::Fuzzy,
            score,
            ambiguous,
        });
        old_used[old_idx] = true;
        new_used[new_idx] = true;
    }
}

fn match_same_file_signature(
    old: &[Symbol],
    new: &[Symbol],
    pairs: &mut Vec<Pair>,
    old_used: &mut [bool],
    new_used: &mut [bool],
) {
    for (old_idx, old_sym) in old.iter().enumerate() {
        if old_used[old_idx] {
            continue;
        }
        let mut best: Option<(usize, u32, f64)> = None;
        let mut viable = 0usize;
        for (new_idx, new_sym) in new.iter().enumerate() {
            if new_used[new_idx]
                || new_sym.kind != old_sym.kind
                || new_sym.file != old_sym.file
                || new_sym.signature_hash != old_sym.signature_hash
                || new_sym.name == old_sym.name
            {
                continue;
            }
            let distance = old_sym.range.start_line.abs_diff(new_sym.range.start_line);
            let name_sim = name_similarity(&old_sym.name, &new_sym.name);
            if distance > 2 && name_sim < 0.3 {
                continue;
            }
            viable += 1;
            let replace = best
                .map(|(_, best_distance, best_name)| {
                    distance < best_distance || (distance == best_distance && name_sim > best_name)
                })
                .unwrap_or(true);
            if replace {
                best = Some((new_idx, distance, name_sim));
            }
        }
        if let Some((new_idx, _, _)) = best {
            pairs.push(Pair {
                old_idx,
                new_idx,
                stage: MatchStage::SameFileSignature,
                score: 0.78,
                ambiguous: viable > 1,
            });
            old_used[old_idx] = true;
            new_used[new_idx] = true;
        }
    }
}

fn match_children_of_moved_parents(
    old: &[Symbol],
    new: &[Symbol],
    parent_map: &HashMap<String, String>,
    pairs: &mut Vec<Pair>,
    old_used: &mut [bool],
    new_used: &mut [bool],
) {
    if parent_map.is_empty() {
        return;
    }
    let mut by_name: HashMap<(SymbolKind, &str, &str), Vec<usize>> = HashMap::new();
    for (idx, sym) in new.iter().enumerate() {
        if new_used[idx] {
            continue;
        }
        let Some(parent) = sym.parent.as_deref() else {
            continue;
        };
        by_name
            .entry((sym.kind, sym.name.as_str(), parent))
            .or_default()
            .push(idx);
    }
    for (old_idx, old_sym) in old.iter().enumerate() {
        if old_used[old_idx] {
            continue;
        }
        let Some(parent) = old_sym.parent.as_deref() else {
            continue;
        };
        let Some(new_parent) = parent_map.get(parent) else {
            continue;
        };
        let Some(candidates) =
            by_name.get(&(old_sym.kind, old_sym.name.as_str(), new_parent.as_str()))
        else {
            continue;
        };
        if let Some(new_idx) = candidates.iter().copied().find(|idx| !new_used[*idx]) {
            pairs.push(Pair {
                old_idx,
                new_idx,
                stage: MatchStage::ParentMapped,
                score: 0.92,
                ambiguous: false,
            });
            old_used[old_idx] = true;
            new_used[new_idx] = true;
        }
    }
}

fn choose_candidate(
    old_sym: &Symbol,
    new: &[Symbol],
    candidates: &[usize],
    new_used: &[bool],
) -> Option<usize> {
    candidates
        .iter()
        .copied()
        .filter(|idx| !new_used[*idx])
        .max_by_key(|idx| {
            let sym = &new[*idx];
            (
                sym.name == old_sym.name,
                sym.qualified_name == old_sym.qualified_name,
                sym.parent == old_sym.parent,
                sym.file == old_sym.file,
                std::cmp::Reverse(line_distance(old_sym, sym)),
            )
        })
}

fn line_distance(a: &Symbol, b: &Symbol) -> u32 {
    a.range.start_line.abs_diff(b.range.start_line)
}

fn size_ratio(a: &Symbol, b: &Symbol) -> f64 {
    let a = a.body_tokens.len().max(1);
    let b = b.body_tokens.len().max(1);
    let (small, large) = if a < b { (a, b) } else { (b, a) };
    small as f64 / large as f64
}

fn build_rename_map(old: &[Symbol], new: &[Symbol], pairs: &[Pair]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in pairs {
        let old_sym = &old[pair.old_idx];
        let new_sym = &new[pair.new_idx];
        if old_sym.name != new_sym.name && old_sym.kind == new_sym.kind {
            map.insert(old_sym.name.clone(), new_sym.name.clone());
        }
    }
    map
}

fn build_parent_move_map(
    old: &[Symbol],
    new: &[Symbol],
    pairs: &[Pair],
) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in pairs {
        let old_sym = &old[pair.old_idx];
        let new_sym = &new[pair.new_idx];
        if matches!(
            old_sym.kind,
            SymbolKind::Class
                | SymbolKind::Struct
                | SymbolKind::Interface
                | SymbolKind::TypeAlias
                | SymbolKind::Module
        ) && old_sym.kind == new_sym.kind
            && (old_sym.file != new_sym.file
                || old_sym.parent != new_sym.parent
                || old_sym.name != new_sym.name)
        {
            map.insert(
                old_sym.qualified_name.clone(),
                new_sym.qualified_name.clone(),
            );
        }
    }
    map
}

fn signature_change_status(
    old: &Symbol,
    new: &Symbol,
    rename_map: &HashMap<String, String>,
) -> (bool, bool) {
    if old.signature_hash == new.signature_hash {
        return (false, false);
    }
    if rename_map.is_empty() {
        return (true, false);
    }
    let old_tokens = normalize_renames(&old.signature_tokens, rename_map, RenameSide::Old);
    let new_tokens = normalize_renames(&new.signature_tokens, rename_map, RenameSide::New);
    let label = format!("sig:{}", old.kind.as_str());
    if hash_tokens(&label, &old_tokens) == hash_tokens(&label, &new_tokens) {
        (false, true)
    } else {
        (true, false)
    }
}

fn body_change_status(
    old: &Symbol,
    new: &Symbol,
    rename_map: &HashMap<String, String>,
) -> (bool, bool) {
    if old.body_hash == new.body_hash {
        return (false, false);
    }
    if rename_map.is_empty() {
        return (true, false);
    }
    let old_tokens = normalize_renames(&old.body_tokens, rename_map, RenameSide::Old);
    let new_tokens = normalize_renames(&new.body_tokens, rename_map, RenameSide::New);
    if hash_tokens("body", &old_tokens) == hash_tokens("body", &new_tokens) {
        (false, true)
    } else {
        (true, false)
    }
}

enum RenameSide {
    Old,
    New,
}

fn normalize_renames(
    tokens: &[Token],
    rename_map: &HashMap<String, String>,
    side: RenameSide,
) -> Vec<Token> {
    let mut out = Vec::with_capacity(tokens.len());
    for token in tokens {
        let mut token = token.clone();
        if token.is_ident {
            match side {
                RenameSide::Old => {
                    if let Some(new_name) = rename_map.get(token.text.as_ref()) {
                        token.text = format!("$renamed:{new_name}").into_boxed_str();
                    }
                }
                RenameSide::New => {
                    if rename_map
                        .values()
                        .any(|new_name| new_name.as_str() == token.text.as_ref())
                    {
                        token.text = format!("$renamed:{}", token.text).into_boxed_str();
                    }
                }
            }
        }
        out.push(token);
    }
    out
}

fn base_evidence(
    old: &Symbol,
    new: &Symbol,
    pair: &Pair,
    body_changed: bool,
    sig_changed: bool,
) -> Vec<String> {
    let mut evidence = Vec::new();
    if !body_changed {
        evidence.push("body_hash_equal".to_string());
    } else if pair.stage == MatchStage::Fuzzy {
        evidence.push("body_hash_similar".to_string());
    }
    if !sig_changed {
        evidence.push("signature_equal".to_string());
    } else {
        evidence.push("signature_changed".to_string());
    }
    if old.name == new.name {
        evidence.push("same_name".to_string());
    } else {
        evidence.push("name_changed".to_string());
    }
    if old.file == new.file {
        evidence.push("same_file".to_string());
    } else {
        evidence.push("different_file".to_string());
    }
    if old.parent == new.parent {
        evidence.push("same_parent".to_string());
    } else {
        evidence.push("different_parent".to_string());
    }
    if pair.stage == MatchStage::SameQualifiedName {
        evidence.push("same_qualified_name".to_string());
    }
    if pair.stage == MatchStage::Fuzzy {
        evidence.push("fuzzy_match".to_string());
    }
    if pair.stage == MatchStage::ParentMapped {
        evidence.push("parent_mapped".to_string());
    }
    if pair.stage == MatchStage::SameFileSignature {
        evidence.push("same_file_signature".to_string());
        if old.range.start_line.abs_diff(new.range.start_line) <= 2 {
            evidence.push("position_similar".to_string());
        }
    }
    evidence
}

fn confidence_for(pair: &Pair, old: &Symbol, new: &Symbol) -> f64 {
    let base = match pair.stage {
        MatchStage::Identity => 1.0,
        MatchStage::SameQualifiedName => 0.95,
        MatchStage::ExactBody => {
            if old.body_tokens.len() >= 6 && new.body_tokens.len() >= 6 {
                0.97
            } else {
                0.90
            }
        }
        MatchStage::SameFileSignature => 0.78,
        MatchStage::ParentMapped => 0.92,
        MatchStage::Fuzzy => pair.score,
    };
    base.min(0.99)
}

#[allow(clippy::too_many_arguments)]
fn build_change(
    kind: ChangeType,
    old: &Symbol,
    new: &Symbol,
    sig_changed: bool,
    body_changed: bool,
    name_changed: bool,
    mut evidence: Vec<String>,
    confidence: f64,
    ambiguous: bool,
    mut attributes: BTreeMap<String, Value>,
) -> Change {
    let mut aspects: Vec<&str> = Vec::new();
    if sig_changed {
        aspects.push("signature");
    }
    if body_changed {
        aspects.push("body");
    }
    if !aspects.is_empty() {
        attributes.insert(
            "aspects".to_string(),
            Value::Array(
                aspects
                    .iter()
                    .map(|a| Value::String(a.to_string()))
                    .collect(),
            ),
        );
    }
    if sig_changed {
        attributes.insert(
            "signature".to_string(),
            json!({
                "before": old.signature_text.clone(),
                "after": new.signature_text.clone(),
            }),
        );
    }
    if name_changed {
        attributes.insert("renamed_from".to_string(), Value::String(old.name.clone()));
    }

    let breaking = is_breaking(kind, old, new, sig_changed);
    attributes.insert("breaking".to_string(), Value::Bool(breaking));
    attributes.insert(
        "public".to_string(),
        Value::Bool(old.is_public || new.is_public),
    );

    let mut confidence = confidence;
    if ambiguous {
        attributes.insert("ambiguous".to_string(), Value::Bool(true));
        push_once(&mut evidence, "ambiguous_candidates");
        confidence = confidence.min(0.84);
    }
    if old.parse_quality == ParseQuality::Degraded {
        confidence = confidence.min(0.69);
        push_once(&mut evidence, "parse_degraded");
    }

    Change {
        id: change_id(kind, old, new),
        kind,
        symbol_kind: new.kind,
        name: new.name.clone(),
        old: Some(location(old)),
        new: Some(location(new)),
        confidence,
        confidence_bucket: Some(ConfidenceBucket::from_score(confidence)),
        evidence,
        attributes,
    }
}

fn is_breaking(kind: ChangeType, old: &Symbol, new: &Symbol, sig_changed: bool) -> bool {
    if !old.is_public && !new.is_public {
        return false;
    }
    match kind {
        ChangeType::Remove | ChangeType::Rename => true,
        ChangeType::Modify => {
            if sig_changed {
                return true;
            }
            matches!(
                new.kind,
                SymbolKind::Class
                    | SymbolKind::Interface
                    | SymbolKind::Struct
                    | SymbolKind::Enum
                    | SymbolKind::TypeAlias
            )
        }
        ChangeType::Move => false,
        ChangeType::Add => false,
    }
}

fn added_change(sym: &Symbol) -> Change {
    let mut evidence = vec!["new_symbol".to_string()];
    let mut confidence = 1.0;
    if sym.parse_quality == ParseQuality::Degraded {
        confidence = 0.69;
        evidence.push("parse_degraded".to_string());
    }
    let mut attributes = BTreeMap::new();
    attributes.insert("breaking".to_string(), Value::Bool(false));
    attributes.insert("public".to_string(), Value::Bool(sym.is_public));
    Change {
        id: format!(
            "chg_{}",
            short_hash(&format!(
                "add:{}:{}:{}",
                sym.file, sym.qualified_name, sym.range.start_line
            ))
        ),
        kind: ChangeType::Add,
        symbol_kind: sym.kind,
        name: sym.name.clone(),
        old: None,
        new: Some(location(sym)),
        confidence,
        confidence_bucket: Some(ConfidenceBucket::from_score(confidence)),
        evidence,
        attributes,
    }
}

fn removed_change(sym: &Symbol) -> Change {
    let mut evidence = vec!["removed_symbol".to_string()];
    let mut confidence = 1.0;
    if sym.parse_quality == ParseQuality::Degraded {
        confidence = 0.69;
        evidence.push("parse_degraded".to_string());
    }
    let mut attributes = BTreeMap::new();
    attributes.insert("breaking".to_string(), Value::Bool(sym.is_public));
    attributes.insert("public".to_string(), Value::Bool(sym.is_public));
    Change {
        id: format!(
            "chg_{}",
            short_hash(&format!(
                "remove:{}:{}:{}",
                sym.file, sym.qualified_name, sym.range.start_line
            ))
        ),
        kind: ChangeType::Remove,
        symbol_kind: sym.kind,
        name: sym.name.clone(),
        old: Some(location(sym)),
        new: None,
        confidence,
        confidence_bucket: Some(ConfidenceBucket::from_score(confidence)),
        evidence,
        attributes,
    }
}

fn location(sym: &Symbol) -> Location {
    Location {
        file: sym.file.clone(),
        qualified_name: sym.qualified_name.clone(),
        range: sym.range,
    }
}

fn change_id(kind: ChangeType, old: &Symbol, new: &Symbol) -> String {
    format!(
        "chg_{}",
        short_hash(&format!(
            "{}:{}:{}:{}:{}:{}:{}",
            kind.as_str(),
            old.file,
            old.qualified_name,
            old.range.start_line,
            new.file,
            new.qualified_name,
            new.range.start_line
        ))
    )
}

fn short_hash(input: &str) -> String {
    let hash = blake3::hash(input.as_bytes());
    hash.to_hex()[..12].to_string()
}

fn file_move_type(old_path: &str, new_path: &str) -> FileChangeType {
    let old_parent = std::path::Path::new(old_path).parent();
    let new_parent = std::path::Path::new(new_path).parent();
    if old_parent == new_parent {
        FileChangeType::Rename
    } else {
        FileChangeType::Move
    }
}

fn push_once(values: &mut Vec<String>, value: &str) {
    if !values.iter().any(|v| v == value) {
        values.push(value.to_string());
    }
}

fn sort_changes(changes: &mut [Change]) {
    changes.sort_by(|a, b| {
        let a_loc = a.new.as_ref().or(a.old.as_ref());
        let b_loc = b.new.as_ref().or(b.old.as_ref());
        let a_file = a_loc.map(|l| l.file.as_str()).unwrap_or("");
        let b_file = b_loc.map(|l| l.file.as_str()).unwrap_or("");
        a_file
            .cmp(b_file)
            .then_with(|| {
                a_loc
                    .map(|l| l.range.start_line)
                    .unwrap_or(0)
                    .cmp(&b_loc.map(|l| l.range.start_line).unwrap_or(0))
            })
            .then_with(|| a.kind.as_str().cmp(b.kind.as_str()))
            .then_with(|| a.name.cmp(&b.name))
    });
}

/// Exposed for tests and the future `--include-local-renames` mode.
pub fn renamed_identifier_set(tokens: &[Token]) -> HashSet<String> {
    tokens
        .iter()
        .filter(|t| t.is_ident)
        .map(|t| t.text.to_ascii_lowercase())
        .collect()
}
