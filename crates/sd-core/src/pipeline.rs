use std::time::Instant;

use similar::{ChangeTag, TextDiff};

use crate::matcher;
use crate::model::{FileUnit, ParseQuality};
use crate::schema::{DiffResponse, EffectiveMode, Options, Stats, Timings, Warning};

#[derive(Clone, Copy, Debug, Default)]
pub struct InputTimings {
    pub load_ms: f64,
    pub parse_ms: f64,
}

pub fn build_response(
    old: &FileUnit,
    new: &FileUnit,
    old_source: &str,
    new_source: &str,
    options: &Options,
    input: InputTimings,
) -> DiffResponse {
    let match_start = Instant::now();
    let result = matcher::diff_units(old, new, options);
    let match_ms = match_start.elapsed().as_secs_f64() * 1000.0;

    let (lines_changed, diff_hunks) = line_stats(old_source, new_source);
    let files_changed = usize::from(old.source_hash != new.source_hash);
    let mut changes = result.changes;
    let mut container_changes = result.container_changes;
    if options.public_only {
        changes.retain(|change| {
            change
                .attributes
                .get("public")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        });
        container_changes.retain(|change| {
            change
                .attributes
                .get("public")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        });
    }
    let semantic_changes = changes.len();
    let latency_ms = input.load_ms + input.parse_ms + match_ms;

    let mut warnings = Vec::new();
    let mut warned = std::collections::BTreeSet::new();
    if old.parse_quality == ParseQuality::Degraded && warned.insert(old.path.clone()) {
        warnings.push(Warning::parse_degraded(&old.path));
    }
    if new.parse_quality == ParseQuality::Degraded && warned.insert(new.path.clone()) {
        warnings.push(Warning::parse_degraded(&new.path));
    }

    let stats = Stats {
        files_changed,
        lines_changed,
        diff_hunks,
        semantic_changes,
        container_changes: container_changes.len(),
        latency_ms,
        timings: Some(Timings {
            load_ms: Some(input.load_ms),
            parse_ms: Some(input.parse_ms),
            match_ms: Some(match_ms),
            render_ms: Some(0.0),
        }),
        cache: None,
    };

    DiffResponse::new(
        new.language,
        options
            .mode
            .effective(usize::from(old.source_hash != new.source_hash)),
        changes,
        container_changes,
        result.file_changes,
        Vec::new(),
        stats,
        warnings,
    )
}

pub fn line_stats(old_source: &str, new_source: &str) -> (usize, usize) {
    if old_source == new_source {
        return (0, 0);
    }
    let diff = TextDiff::from_lines(old_source, new_source);
    let changed = diff
        .iter_all_changes()
        .filter(|change| change.tag() != ChangeTag::Equal)
        .count();
    let hunks = diff.grouped_ops(3).len();
    (changed, hunks)
}

pub fn empty_response(
    language: crate::model::Language,
    options: &Options,
    warnings: Vec<Warning>,
) -> DiffResponse {
    DiffResponse::new(
        language,
        options.mode.effective(0),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Stats::default(),
        warnings,
    )
}

pub fn effective_mode(options: &Options, changed_files: usize) -> EffectiveMode {
    options.mode.effective(changed_files)
}
