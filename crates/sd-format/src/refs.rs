use std::fmt::Write;

use anyhow::{Context, Result};
use sd_core::schema::{ImpactStatus, ReferenceKind, RefsResponse};
use serde::Serialize;

#[derive(Serialize)]
struct RefsReport<'a> {
    v: &'a str,
    symbol: &'a str,
    pattern: &'a str,
    method: &'a str,
    scope: &'a str,
    status: &'a str,
    references: usize,
    code: usize,
    text: usize,
    files_scanned: usize,
    files_total: usize,
    sites: Vec<RefsSite<'a>>,
    truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<&'a str>,
}

#[derive(Serialize)]
struct RefsSite<'a> {
    file: &'a str,
    line: u32,
    column: u32,
    kind: &'a str,
    excerpt: &'a str,
}

pub fn render_toon(response: &RefsResponse) -> Result<String> {
    let report = RefsReport {
        v: &response.schema_version,
        symbol: &response.symbol,
        pattern: &response.pattern,
        method: response.method,
        scope: &response.scope,
        status: status_label(response.status),
        references: response.references,
        code: response.code_references,
        text: response.text_references,
        files_scanned: response.files_scanned,
        files_total: response.files_total,
        sites: response
            .sites
            .iter()
            .map(|site| RefsSite {
                file: &site.file,
                line: site.line,
                column: site.column,
                kind: kind_label(site.kind),
                excerpt: &site.excerpt,
            })
            .collect(),
        truncated: response.truncated,
        note: response.note.as_deref(),
    };
    toon_format::encode_default(&report).context("failed to encode TOON")
}

pub fn render_text(response: &RefsResponse) -> String {
    let mut out = String::new();
    let status = match response.status {
        ImpactStatus::ReferencesFound => format!("{} references", response.references),
        ImpactStatus::NoReferencesFound => "no references found".to_string(),
        ImpactStatus::NotChecked => "not checked".to_string(),
    };
    let _ = writeln!(
        out,
        "{} · {} (code {}, text {}) · {} · {} · {}/{} files",
        response.symbol,
        status,
        response.code_references,
        response.text_references,
        response.method,
        response.scope,
        response.files_scanned,
        response.files_total,
    );
    for site in &response.sites {
        let _ = writeln!(
            out,
            "  {}:{}:{}  {:<7} {}",
            site.file,
            site.line,
            site.column,
            kind_label(site.kind),
            site.excerpt
        );
    }
    if response.truncated {
        let _ = writeln!(out, "  … more sites not shown");
    }
    if let Some(note) = &response.note {
        let _ = writeln!(out, "note: {note}");
    }
    out
}

fn status_label(status: ImpactStatus) -> &'static str {
    match status {
        ImpactStatus::ReferencesFound => "found",
        ImpactStatus::NoReferencesFound => "none",
        ImpactStatus::NotChecked => "unchecked",
    }
}

fn kind_label(kind: ReferenceKind) -> &'static str {
    match kind {
        ReferenceKind::Code => "code",
        ReferenceKind::Comment => "comment",
        ReferenceKind::String => "string",
        ReferenceKind::Doc => "doc",
    }
}
