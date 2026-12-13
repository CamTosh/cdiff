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
    files: Vec<FileRow<'a>>,
    changes: Vec<ChangeRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    container_changes: Vec<ContainerRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    renames: Vec<RenameRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    signatures: Vec<SignatureRow<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    file_changes: Vec<FileChangeRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<WarningRow<'a>>,
}

#[derive(Serialize)]
struct FileRow<'a> {
    id: usize,
    path: &'a str,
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
struct FileChangeRow {
    #[serde(rename = "type")]
    change_type: &'static str,
    from: usize,
    to: usize,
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
        summary: format!(
            "{} {}, {} container {}, {} {}, {} lines, {:.0}ms",
            response.stats.semantic_changes,
            plural(response.stats.semantic_changes, "change", "changes"),
            response.stats.container_changes,
            plural(response.stats.container_changes, "change", "changes"),
            response.stats.files_changed,
            plural(response.stats.files_changed, "file", "files"),
            response.stats.lines_changed,
            response.stats.latency_ms
        ),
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
        files,
        changes,
        container_changes,
        renames,
        signatures,
        file_changes,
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
    }
}
