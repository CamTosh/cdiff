use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use sd_core::model::{ContainerKind, SymbolKind};
use sd_core::schema::{DiffResponse, FileChangeType};
use serde::Serialize;

#[derive(Serialize)]
struct ToonReport<'a> {
    v: &'a str,
    lang: &'a str,
    summary: String,
    risk: &'a str,
    risk_reasons: Vec<&'a str>,
    counts: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    commit: Option<String>,
    detail: &'a str,
    coverage: String,
    control_coverage: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<String>,
    /// Whole-set totals for the filtered change set, before paging.
    #[serde(skip_serializing_if = "Option::is_none")]
    aggregates: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    agg_kind: Vec<AggKindRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    agg_role: Vec<AggRoleRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    agg_group: Vec<AggGroupRow<'a>>,
    files: Vec<FileRow<'a>>,
    changes: Vec<ChangeRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    controls: Vec<ControlRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    container_changes: Vec<ContainerRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    renames: Vec<RenameRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    signatures: Vec<SignatureRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    branches: Vec<BranchRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    file_changes: Vec<FileChangeRow>,
    /// One table for a manifest: paths plus add/del/role, no duplicate `files`
    /// and `file_changes` ID tables.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    manifest_files: Vec<ManifestFileRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    dependencies: Vec<DependencyRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hunks: Vec<HunkRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    impact: Vec<ImpactRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    skipped: Vec<SkippedRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    excluded: Vec<PathRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<WarningRow<'a>>,
}

#[derive(Serialize)]
struct FileRow<'a> {
    id: usize,
    path: &'a str,
}

#[derive(Serialize)]
struct AggKindRow<'a> {
    kind: &'a str,
    changes: usize,
    breaking: usize,
}

#[derive(Serialize)]
struct AggRoleRow<'a> {
    role: &'a str,
    changes: usize,
    breaking: usize,
}

#[derive(Serialize)]
struct AggGroupRow<'a> {
    key: &'a str,
    role: &'a str,
    changes: usize,
    breaking: usize,
    kinds: String,
}

#[derive(Serialize)]
struct ChangeRow<'a> {
    n: usize,
    #[serde(rename = "type")]
    change_type: &'a str,
    kind: &'a str,
    name: &'a str,
    old_file: usize,
    old_line: u32,
    new_file: usize,
    new_line: u32,
    confidence: u32,
    flags: String,
    role: &'static str,
}

#[derive(Serialize)]
struct ControlRow<'a> {
    n: usize,
    #[serde(rename = "type")]
    change_type: &'a str,
    kind: &'a str,
    expression: &'a str,
    old_file: usize,
    old_line: u32,
    new_file: usize,
    new_line: u32,
    confidence: u32,
    flags: String,
    scope: &'a str,
    branch: String,
    label: &'a str,
}

#[derive(Serialize)]
struct ContainerRow<'a> {
    n: usize,
    #[serde(rename = "type")]
    change_type: &'a str,
    ckind: &'a str,
    name: &'a str,
    old_file: usize,
    old_line: u32,
    new_file: usize,
    new_line: u32,
    confidence: u32,
    flags: String,
    role: &'static str,
}

#[derive(Serialize)]
struct RenameRow<'a> {
    n: usize,
    from: &'a str,
    to: &'a str,
}

#[derive(Serialize)]
struct SignatureRow<'a> {
    n: usize,
    before: &'a str,
    after: &'a str,
}

#[derive(Serialize)]
struct DependencyRow {
    file: usize,
    added: String,
    removed: String,
}

#[derive(Serialize)]
struct BranchRow<'a> {
    n: usize,
    before: &'a str,
    after: &'a str,
}

#[derive(Serialize)]
struct FileChangeRow {
    #[serde(rename = "type")]
    change_type: &'static str,
    from: usize,
    to: usize,
    add: String,
    del: String,
    role: &'static str,
}

#[derive(Serialize)]
struct ManifestFileRow<'a> {
    #[serde(rename = "type")]
    change_type: &'static str,
    path: &'a str,
    add: String,
    del: String,
    role: &'static str,
}

#[derive(Serialize)]
struct HunkRow {
    n: usize,
    old: String,
    new: String,
    removed: String,
    added: String,
    truncated: bool,
}

#[derive(Serialize)]
struct ImpactRow {
    n: usize,
    kind: &'static str,
    status: &'static str,
    method: &'static str,
    refs: usize,
    code: usize,
    text: usize,
    scope: String,
    sites: String,
    truncated: bool,
}

#[derive(Serialize)]
struct SkippedRow<'a> {
    path: &'a str,
    reason: &'a str,
}

#[derive(Serialize)]
struct PathRow<'a> {
    path: &'a str,
}

#[derive(Serialize)]
struct WarningRow<'a> {
    code: &'a str,
    file: usize,
    msg: &'a str,
}

pub fn render(response: &DiffResponse) -> Result<String> {
    let mut paths = BTreeSet::new();
    for change in &response.changes {
        if let Some(location) = &change.old {
            paths.insert(location.file.as_str());
        }
        if let Some(location) = &change.new {
            paths.insert(location.file.as_str());
        }
    }
    for change in &response.container_changes {
        if let Some(location) = &change.old {
            paths.insert(location.file.as_str());
        }
        if let Some(location) = &change.new {
            paths.insert(location.file.as_str());
        }
    }
    for change in &response.control_changes {
        if let Some(location) = &change.old {
            paths.insert(location.file.as_str());
        }
        if let Some(location) = &change.new {
            paths.insert(location.file.as_str());
        }
    }
    for change in &response.file_changes {
        if let Some(path) = &change.old_path {
            paths.insert(path.as_str());
        }
        if let Some(path) = &change.new_path {
            paths.insert(path.as_str());
        }
    }
    for warning in &response.warnings {
        if let Some(file) = &warning.file {
            paths.insert(file.as_str());
        }
    }
    for change in &response.dependency_changes {
        paths.insert(change.file.as_str());
    }
    for skipped in &response.coverage.skipped {
        paths.insert(skipped.path.as_str());
    }

    let files: Vec<FileRow<'_>> = paths
        .iter()
        .enumerate()
        .map(|(idx, path)| FileRow { id: idx + 1, path })
        .collect();
    let file_ids: BTreeMap<&str, usize> = files.iter().map(|row| (row.path, row.id)).collect();
    let file_id = |path: Option<&str>| -> usize {
        path.and_then(|path| file_ids.get(path).copied())
            .unwrap_or(0)
    };

    let mut changes = Vec::with_capacity(response.changes.len());
    let mut renames = Vec::new();
    let mut signatures = Vec::new();
    let mut branches = Vec::new();
    for (idx, change) in response.changes.iter().enumerate() {
        let n = idx + 1;
        let (of, ol) = change
            .old
            .as_ref()
            .map(|location| {
                (
                    file_id(Some(location.file.as_str())),
                    location.range.start_line,
                )
            })
            .unwrap_or((0, 0));
        let (nf, nl) = change
            .new
            .as_ref()
            .map(|location| {
                (
                    file_id(Some(location.file.as_str())),
                    location.range.start_line,
                )
            })
            .unwrap_or((0, 0));
        let mut flags = String::new();
        if change
            .attributes
            .get("breaking")
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
        {
            flags.push('B');
        }
        if change
            .evidence
            .iter()
            .any(|evidence| evidence == "parse_degraded")
        {
            flags.push('P');
        }
        if change.confidence < 0.80 {
            flags.push('?');
        }
        if change
            .evidence
            .iter()
            .any(|evidence| evidence == "ambiguous_candidates")
        {
            flags.push('A');
        }
        if flags.is_empty() {
            flags.push('x');
        }

        changes.push(ChangeRow {
            n,
            change_type: change.kind.as_str(),
            kind: symbol_kind_code(change.symbol_kind),
            name: &change.name,
            old_file: of,
            old_line: ol,
            new_file: nf,
            new_line: nl,
            confidence: (change.confidence * 100.0).round() as u32,
            flags,
            role: change.role.map(|role| role.as_str()).unwrap_or(""),
        });

        if let Some(from) = change
            .attributes
            .get("renamed_from")
            .and_then(|value| value.as_str())
        {
            renames.push(RenameRow {
                n,
                from,
                to: &change.name,
            });
        }

        let branch_attr = change
            .attributes
            .get("branch")
            .and_then(|value| value.as_object());
        let before = branch_attr
            .and_then(|branch| branch.get("before"))
            .and_then(|value| value.as_str())
            .or_else(|| {
                change
                    .old
                    .as_ref()
                    .and_then(|location| location.branch.as_deref())
            });
        let after = branch_attr
            .and_then(|branch| branch.get("after"))
            .and_then(|value| value.as_str())
            .or_else(|| {
                change
                    .new
                    .as_ref()
                    .and_then(|location| location.branch.as_deref())
            });
        if before.is_some() || after.is_some() {
            branches.push(BranchRow {
                n,
                before: before.unwrap_or(""),
                after: after.unwrap_or(""),
            });
        }
        if let Some(signature) = change
            .attributes
            .get("signature")
            .and_then(|value| value.as_object())
        {
            let before = signature
                .get("before")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let after = signature
                .get("after")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            signatures.push(SignatureRow { n, before, after });
        }
    }

    let mut hunks = Vec::new();
    let mut impacts = Vec::new();
    for (idx, change) in response.changes.iter().enumerate() {
        let n = idx + 1;
        for hunk in &change.hunks {
            let old = hunk
                .old
                .map(|range| format!("{}-{}", range.start_line, range.end_line))
                .unwrap_or_default();
            let new = hunk
                .new
                .map(|range| format!("{}-{}", range.start_line, range.end_line))
                .unwrap_or_default();
            hunks.push(HunkRow {
                n,
                old,
                new,
                removed: hunk
                    .removed
                    .iter()
                    .map(|line| format!("-{line}"))
                    .collect::<Vec<_>>()
                    .join("|"),
                added: hunk
                    .added
                    .iter()
                    .map(|line| format!("+{line}"))
                    .collect::<Vec<_>>()
                    .join("|"),
                truncated: hunk.truncated,
            });
        }
        if let Some(impact) = &change.impact {
            impacts.push(ImpactRow {
                n,
                kind: match impact.kind {
                    sd_core::schema::ImpactKind::StaleReferences => "stale",
                    sd_core::schema::ImpactKind::CallSites => "calls",
                },
                status: match impact.status {
                    sd_core::schema::ImpactStatus::ReferencesFound => "found",
                    sd_core::schema::ImpactStatus::NoReferencesFound => "none",
                    sd_core::schema::ImpactStatus::NotChecked => "unchecked",
                },
                method: impact.method,
                refs: impact.references,
                code: impact.code_references,
                text: impact.text_references,
                scope: impact.scope.clone(),
                sites: impact
                    .sites
                    .iter()
                    .map(|site| format!("{}:{}", site.file, site.line))
                    .collect::<Vec<_>>()
                    .join("|"),
                truncated: impact.truncated,
            });
        }
    }

    let skipped: Vec<SkippedRow<'_>> = response
        .coverage
        .skipped
        .iter()
        .map(|skipped| SkippedRow {
            path: &skipped.path,
            reason: skipped.reason.as_str(),
        })
        .collect();
    let excluded: Vec<PathRow<'_>> = response
        .coverage
        .excluded
        .iter()
        .map(|path| PathRow { path })
        .collect();

    let scope = if response.coverage.scope.is_empty() {
        String::new()
    } else {
        format!(" scope={}", response.coverage.scope.join(","))
    };
    let coverage = format!(
        "seen={} parsed={} skipped={} degraded={} generated={} manifest={} manifest_files={} excluded={} skipped_truncated={}{}",
        response.coverage.files_seen,
        response.coverage.files_parsed,
        response.coverage.files_skipped,
        response.coverage.files_degraded,
        response.coverage.generated_files,
        response.coverage.manifest_only,
        response.coverage.manifest_only_files,
        response.coverage.excluded_files,
        response.coverage.skipped_truncated,
        scope
    );
    let control_coverage = format!(
        "langs={} nodes_old={} nodes_new={} unsupported={}",
        response.control_coverage.supported_languages.join(","),
        response.control_coverage.nodes_old,
        response.control_coverage.nodes_new,
        response.control_coverage.files_unsupported
    );

    let (aggregates, agg_kind, agg_role, agg_group) = match &response.aggregates {
        Some(aggregates) => (
            Some(format!(
                "changes={} files_seen={} files_with_changes={} breaking={} group_by={}{}",
                aggregates.changes,
                aggregates.files_seen,
                aggregates.files_with_changes,
                aggregates.breaking,
                aggregates.group_by,
                if aggregates.groups_truncated {
                    " groups_truncated=true"
                } else {
                    ""
                }
            )),
            aggregates
                .by_kind
                .iter()
                .map(|kind| AggKindRow {
                    kind: kind.kind.as_str(),
                    changes: kind.changes,
                    breaking: kind.breaking,
                })
                .collect(),
            aggregates
                .by_role
                .iter()
                .map(|role| AggRoleRow {
                    role: role.role.as_str(),
                    changes: role.changes,
                    breaking: role.breaking,
                })
                .collect(),
            aggregates
                .groups
                .iter()
                .map(|group| AggGroupRow {
                    key: &group.key,
                    role: group.role.map(|role| role.as_str()).unwrap_or(""),
                    changes: group.changes,
                    breaking: group.breaking,
                    kinds: group
                        .kinds
                        .iter()
                        .map(|kind| format!("{}={}", kind.kind.as_str(), kind.changes))
                        .collect::<Vec<_>>()
                        .join(","),
                })
                .collect(),
        ),
        None => (None, Vec::new(), Vec::new(), Vec::new()),
    };

    let page = response.pagination.as_ref().map(|pagination| {
        let mut text = format!(
            "changes {}/{} (offset {}, limit {}), containers {}/{}, file rows {}/{}",
            pagination.changes.returned,
            pagination.changes.total,
            pagination.changes.offset,
            pagination.changes.limit,
            pagination.container_changes.returned,
            pagination.container_changes.total,
            pagination.files.returned,
            pagination.files.total
        );
        if let Some(hint) = &pagination.hint {
            text.push_str("; ");
            text.push_str(hint);
        }
        text
    });

    let container_changes: Vec<ContainerRow<'_>> = response
        .container_changes
        .iter()
        .enumerate()
        .map(|(idx, change)| {
            let (of, ol) = change
                .old
                .as_ref()
                .map(|location| {
                    (
                        file_id(Some(location.file.as_str())),
                        location.range.start_line,
                    )
                })
                .unwrap_or((0, 0));
            let (nf, nl) = change
                .new
                .as_ref()
                .map(|location| {
                    (
                        file_id(Some(location.file.as_str())),
                        location.range.start_line,
                    )
                })
                .unwrap_or((0, 0));
            let mut flags = String::new();
            if change
                .attributes
                .get("breaking")
                .and_then(|value| value.as_bool())
                .unwrap_or(false)
            {
                flags.push('B');
            }
            if change.confidence < 0.80 {
                flags.push('?');
            }
            if change
                .evidence
                .iter()
                .any(|evidence| evidence == "ambiguous_candidates")
            {
                flags.push('A');
            }
            if flags.is_empty() {
                flags.push('x');
            }
            ContainerRow {
                n: idx + 1,
                change_type: change.kind.as_str(),
                ckind: container_kind_code(change.container_kind),
                name: &change.name,
                old_file: of,
                old_line: ol,
                new_file: nf,
                new_line: nl,
                confidence: (change.confidence * 100.0).round() as u32,
                flags,
                role: change.role.map(|role| role.as_str()).unwrap_or(""),
            }
        })
        .collect();

    let controls: Vec<ControlRow<'_>> = response
        .control_changes
        .iter()
        .enumerate()
        .map(|(idx, change)| {
            let old = change.old.as_ref();
            let new = change.new.as_ref();
            let location = new.or(old);
            let mut flags = String::new();
            if change
                .attributes
                .get("ambiguous")
                .and_then(|value| value.as_bool())
                .unwrap_or(false)
            {
                flags.push('A');
            }
            if change.confidence < 0.80 {
                flags.push('?');
            }
            if change
                .evidence
                .iter()
                .any(|evidence| evidence == "parse_degraded")
            {
                flags.push('D');
            }
            if flags.is_empty() {
                flags.push('x');
            }
            ControlRow {
                n: idx + 1,
                change_type: change.kind.as_str(),
                kind: change.control_kind.as_str(),
                expression: &change.expression,
                old_file: file_id(old.map(|value| value.file.as_str())),
                old_line: old.map(|value| value.range.start_line).unwrap_or(0),
                new_file: file_id(new.map(|value| value.file.as_str())),
                new_line: new.map(|value| value.range.start_line).unwrap_or(0),
                confidence: (change.confidence * 100.0).round() as u32,
                flags,
                scope: location
                    .and_then(|value| value.enclosing.as_deref().or(value.container.as_deref()))
                    .unwrap_or(""),
                branch: location
                    .map(|value| value.branch_path.join("/"))
                    .unwrap_or_default(),
                label: location
                    .and_then(|value| value.label.as_deref())
                    .unwrap_or(""),
            }
        })
        .collect();

    let file_changes: Vec<FileChangeRow> = response
        .file_changes
        .iter()
        .map(|change| FileChangeRow {
            change_type: file_change_code(change.kind),
            from: file_id(change.old_path.as_deref()),
            to: file_id(change.new_path.as_deref()),
            add: change
                .insertions
                .map(|value| value.to_string())
                .unwrap_or_default(),
            del: change
                .deletions
                .map(|value| value.to_string())
                .unwrap_or_default(),
            role: change.role.map(|role| role.as_str()).unwrap_or(""),
        })
        .collect();

    let manifest_files: Vec<ManifestFileRow<'_>> =
        if response.detail == sd_core::schema::Detail::Manifest {
            response
                .file_changes
                .iter()
                .map(|change| ManifestFileRow {
                    change_type: file_change_code(change.kind),
                    path: change
                        .new_path
                        .as_deref()
                        .or(change.old_path.as_deref())
                        .unwrap_or(""),
                    add: change
                        .insertions
                        .map(|value| value.to_string())
                        .unwrap_or_default(),
                    del: change
                        .deletions
                        .map(|value| value.to_string())
                        .unwrap_or_default(),
                    role: change.role.map(|role| role.as_str()).unwrap_or(""),
                })
                .collect()
        } else {
            Vec::new()
        };

    let dependencies: Vec<DependencyRow> = response
        .dependency_changes
        .iter()
        .map(|change| DependencyRow {
            file: file_id(Some(change.file.as_str())),
            added: change
                .added
                .iter()
                .map(|import| format!("+{import}"))
                .collect::<Vec<_>>()
                .join("|"),
            removed: change
                .removed
                .iter()
                .map(|import| format!("-{import}"))
                .collect::<Vec<_>>()
                .join("|"),
        })
        .collect();

    let warnings: Vec<WarningRow<'_>> = response
        .warnings
        .iter()
        .map(|warning| WarningRow {
            code: &warning.code,
            file: file_id(warning.file.as_deref()),
            msg: &warning.message,
        })
        .collect();

    let commit = response
        .commit
        .as_deref()
        .map(|sha| sha.chars().take(12).collect::<String>());

    let report = ToonReport {
        v: &response.schema_version,
        lang: &response.language,
        summary: if response.detail == sd_core::schema::Detail::Manifest {
            response.summary.clone()
        } else {
            let mut summary = format!(
                "{} {}, {} container {}, {} file {}, {} of {} parsed, {} lines, {:.0}ms",
                response.stats.semantic_changes,
                plural(response.stats.semantic_changes, "change", "changes"),
                response.stats.container_changes,
                plural(response.stats.container_changes, "change", "changes"),
                response.stats.file_changes,
                plural(response.stats.file_changes, "change", "changes"),
                response.stats.files_parsed,
                response.stats.files_changed,
                response.stats.lines_changed,
                response.stats.latency_ms
            );
            let unparsed = response
                .stats
                .files_skipped
                .saturating_sub(response.coverage.generated_files);
            if unparsed > 0 {
                summary.push_str(&format!(", {unparsed} unparsed"));
            }
            if response.coverage.generated_files > 0 {
                summary.push_str(&format!(
                    ", {} generated skipped",
                    response.coverage.generated_files
                ));
            }
            summary
        },
        risk: response.risk.level.as_str(),
        risk_reasons: response.risk.reasons.iter().map(String::as_str).collect(),
        counts: format!(
            "add={} remove={} rename={} moved={} modify={} breaking={} containers={}",
            response.counts.add,
            response.counts.remove,
            response.counts.rename,
            response.counts.moved,
            response.counts.modify,
            response.counts.breaking,
            response.counts.containers
        ),
        commit,
        detail: response.detail.as_str(),
        coverage,
        control_coverage,
        page,
        aggregates,
        agg_kind,
        agg_role,
        agg_group,
        files: if response.detail == sd_core::schema::Detail::Manifest {
            Vec::new()
        } else {
            files
        },
        changes,
        controls,
        container_changes,
        renames,
        signatures,
        branches,
        file_changes: if response.detail == sd_core::schema::Detail::Manifest {
            Vec::new()
        } else {
            file_changes
        },
        manifest_files,
        dependencies,
        hunks,
        impact: impacts,
        skipped,
        excluded,
        warnings,
    };

    toon_format::encode_default(&report).context("failed to encode TOON")
}

fn symbol_kind_code(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Function => "fn",
        SymbolKind::Method => "meth",
        SymbolKind::Class => "class",
        SymbolKind::Interface => "iface",
        SymbolKind::TypeAlias => "type",
        SymbolKind::Struct => "struct",
        SymbolKind::Enum => "enum",
        SymbolKind::Const => "const",
        SymbolKind::Var => "var",
        SymbolKind::Module => "mod",
        SymbolKind::Field => "field",
        SymbolKind::Macro => "mac",
    }
}

fn container_kind_code(kind: ContainerKind) -> &'static str {
    match kind {
        ContainerKind::Impl => "impl",
        ContainerKind::Trait => "trait",
        ContainerKind::Namespace => "ns",
        ContainerKind::Module => "mod",
        ContainerKind::Extension => "ext",
    }
}

fn plural<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str {
    if count == 1 {
        one
    } else {
        many
    }
}

fn file_change_code(kind: FileChangeType) -> &'static str {
    match kind {
        FileChangeType::Add => "add",
        FileChangeType::Remove => "remove",
        FileChangeType::Rename => "rename",
        FileChangeType::Move => "move",
        FileChangeType::Modify => "modify",
    }
}
