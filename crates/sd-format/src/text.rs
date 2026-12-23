use std::fmt::Write;

use sd_core::schema::DiffResponse;

pub fn render(response: &DiffResponse) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} · {:.1} ms engine",
        response.summary, response.stats.latency_ms
    );
    let _ = writeln!(
        out,
        "risk {}: {}",
        response.risk.level.as_str(),
        response.risk.reasons.join(", ")
    );
    let _ = writeln!(out, "detail {}", response.detail.as_str());
    let _ = writeln!(
        out,
        "coverage seen={} parsed={} skipped={} degraded={} generated={} manifest_files={} excluded={}{}",
        response.coverage.files_seen,
        response.coverage.files_parsed,
        response.coverage.files_skipped,
        response.coverage.files_degraded,
        response.coverage.generated_files,
        response.coverage.manifest_only_files,
        response.coverage.excluded_files,
        if response.coverage.manifest_only {
            " (manifest only; nothing parsed)"
        } else {
            ""
        }
    );
    if !response.coverage.scope.is_empty() {
        let excluded = if response.coverage.excluded.is_empty() {
            String::new()
        } else {
            let shown = response
                .coverage
                .excluded
                .iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            let more = response.coverage.excluded.len().saturating_sub(5);
            format!(
                ": {shown}{}",
                if more > 0 {
                    format!(", … +{more}")
                } else {
                    String::new()
                }
            )
        };
        let _ = writeln!(
            out,
            "scope  {} ({} changed files excluded{}{})",
            response.coverage.scope.join(" "),
            response.coverage.excluded_files,
            excluded,
            if response.coverage.excluded_truncated {
                ", list truncated"
            } else {
                ""
            }
        );
    }
    if let Some(scan) = &response.coverage.impact_scan {
        let _ = writeln!(
            out,
            "impact scan {} {} ({}/{} files{})",
            scan.scope,
            scan.method,
            scan.files_scanned,
            scan.files_total,
            if scan.truncated { ", truncated" } else { "" }
        );
    }
    let _ = writeln!(
        out,
        "counts add={} remove={} rename={} moved={} modify={} breaking={} containers={}",
        response.counts.add,
        response.counts.remove,
        response.counts.rename,
        response.counts.moved,
        response.counts.modify,
        response.counts.breaking,
        response.counts.containers
    );
    if let Some(commit) = &response.commit {
        let short = commit.chars().take(12).collect::<String>();
        let _ = writeln!(out, "commit {short}");
    }
    if let Some(aggregates) = &response.aggregates {
        let _ = writeln!(
            out,
            "aggregate changes={} files_seen={} files_with_changes={} breaking={} group_by={}{}",
            aggregates.changes,
            aggregates.files_seen,
            aggregates.files_with_changes,
            aggregates.breaking,
            aggregates.group_by,
            if aggregates.groups_truncated {
                " (groups truncated)"
            } else {
                ""
            }
        );
        let roles = aggregates
            .by_role
            .iter()
            .map(|role| format!("{}={}", role.role.as_str(), role.changes))
            .collect::<Vec<_>>()
            .join(" ");
        if !roles.is_empty() {
            let _ = writeln!(out, "  roles {roles}");
        }
        let kinds = aggregates
            .by_kind
            .iter()
            .map(|kind| format!("{}={}", kind.kind.as_str(), kind.changes))
            .collect::<Vec<_>>()
            .join(" ");
        if !kinds.is_empty() {
            let _ = writeln!(out, "  kinds {kinds}");
        }
        for group in aggregates.groups.iter().take(40) {
            let role = group.role.map(|role| role.as_str()).unwrap_or("");
            let kinds = group
                .kinds
                .iter()
                .map(|kind| format!("{}={}", kind.kind.as_str(), kind.changes))
                .collect::<Vec<_>>()
                .join(",");
            let _ = writeln!(
                out,
                "  {:<40} {:>4} changes  breaking={:<3} role={:<9} {kinds}",
                group.key, group.changes, group.breaking, role
            );
        }
        if aggregates.groups.len() > 40 {
            let _ = writeln!(out, "  … {} more groups", aggregates.groups.len() - 40);
        }
    }
    if let Some(pagination) = &response.pagination {
        let _ = writeln!(
            out,
            "page   changes {}/{} containers {}/{} file rows {}/{}",
            pagination.changes.returned,
            pagination.changes.total,
            pagination.container_changes.returned,
            pagination.container_changes.total,
            pagination.files.returned,
            pagination.files.total
        );
        if let Some(hint) = &pagination.hint {
            let _ = writeln!(out, "       {hint}");
        }
    }
    if !response.file_changes.is_empty() {
        let _ = writeln!(out);
        for change in &response.file_changes {
            let counts = match (change.insertions, change.deletions) {
                (Some(add), Some(del)) => format!(" (+{add} -{del})"),
                _ => String::new(),
            };
            let role = change
                .role
                .map(|role| format!(" [{}]", role.as_str()))
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "  file {:<8} {}{}{}{}",
                file_change_label(change.kind),
                change
                    .old_path
                    .as_deref()
                    .map(|path| format!("{path} -> "))
                    .unwrap_or_default(),
                change.new_path.as_deref().unwrap_or(""),
                counts,
                role
            );
        }
    }
    if !response.dependency_changes.is_empty() {
        let _ = writeln!(out);
        for change in &response.dependency_changes {
            let mut parts = Vec::new();
            parts.extend(change.added.iter().map(|import| format!("+{import}")));
            parts.extend(change.removed.iter().map(|import| format!("-{import}")));
            let _ = writeln!(out, "  dependency {} {}", change.file, parts.join(" "));
        }
    }
    if response.coverage.manifest_only {
        for skipped in &response.coverage.skipped {
            let _ = writeln!(
                out,
                "  unparsed {} ({})",
                skipped.path,
                skipped.reason.as_str()
            );
        }
    }
    if !response.changes.is_empty() {
        let _ = writeln!(out);
    }
    for change in &response.changes {
        let branch = change
            .new
            .as_ref()
            .and_then(|location| location.branch.as_deref())
            .or_else(|| {
                change
                    .old
                    .as_ref()
                    .and_then(|location| location.branch.as_deref())
            });
        let location = change
            .new
            .as_ref()
            .or(change.old.as_ref())
            .map(|loc| {
                let base = format!("{}:{}", loc.file, loc.range.start_line);
                if let Some(branch) = branch {
                    format!("{base} [{branch}]")
                } else {
                    base
                }
            })
            .unwrap_or_default();
        let name = match (&change.old, &change.new) {
            (Some(old), Some(new)) if old.qualified_name != new.qualified_name => {
                format!("{} → {}", old.qualified_name, new.qualified_name)
            }
            _ => change.name.clone(),
        };
        let role = change
            .role
            .map(|role| format!(" [{}]", role.as_str()))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "  {:<8} {:<10} {:<40} {}{}",
            change.kind.as_str(),
            change.symbol_kind.as_str(),
            name,
            location,
            role
        );
        if let Some(branch) = change.attributes.get("branch").and_then(|v| v.as_object()) {
            let before = branch
                .get("before")
                .and_then(|v| v.as_str())
                .unwrap_or("unconditional");
            let after = branch
                .get("after")
                .and_then(|v| v.as_str())
                .unwrap_or("unconditional");
            let _ = writeln!(out, "             branch     {before} → {after}");
        }
        if let Some(signature) = change
            .attributes
            .get("signature")
            .and_then(|v| v.as_object())
        {
            if let (Some(before), Some(after)) = (
                signature.get("before").and_then(|v| v.as_str()),
                signature.get("after").and_then(|v| v.as_str()),
            ) {
                let _ = writeln!(out, "             signature  {before}");
                let _ = writeln!(out, "                     → {after}");
            }
        }
        for hunk in &change.hunks {
            let location = match (hunk.old, hunk.new) {
                (Some(old), Some(new)) => {
                    format!("-{} +{}", old.start_line, new.start_line)
                }
                (Some(old), None) => format!("-{}", old.start_line),
                (None, Some(new)) => format!("+{}", new.start_line),
                (None, None) => "changed".to_string(),
            };
            let _ = writeln!(out, "             hunk {location}");
            for line in &hunk.removed {
                let _ = writeln!(out, "               -{line}");
            }
            for line in &hunk.added {
                let _ = writeln!(out, "               +{line}");
            }
            if hunk.truncated {
                let _ = writeln!(out, "               … truncated");
            }
        }
        if let Some(impact) = &change.impact {
            let label = match impact.kind {
                sd_core::schema::ImpactKind::StaleReferences => "stale references",
                sd_core::schema::ImpactKind::CallSites => "call sites",
            };
            let status = match impact.status {
                sd_core::schema::ImpactStatus::ReferencesFound => {
                    format!("{} {}", impact.references, label)
                }
                sd_core::schema::ImpactStatus::NoReferencesFound => {
                    format!("no textual {label} found")
                }
                sd_core::schema::ImpactStatus::NotChecked => "not checked".to_string(),
            };
            let _ = writeln!(
                out,
                "             impact {status} ({}; code {}, text {})",
                impact.scope, impact.code_references, impact.text_references
            );
            for site in &impact.sites {
                let _ = writeln!(
                    out,
                    "               {}:{}  {}",
                    site.file, site.line, site.excerpt
                );
            }
            if impact.truncated {
                let _ = writeln!(out, "               … more sites not shown");
            }
        }
    }
    if !response.container_changes.is_empty() {
        let _ = writeln!(out);
    }
    for change in &response.container_changes {
        let branch = change
            .new
            .as_ref()
            .and_then(|location| location.branch.as_deref())
            .or_else(|| {
                change
                    .old
                    .as_ref()
                    .and_then(|location| location.branch.as_deref())
            });
        let location = change
            .new
            .as_ref()
            .or(change.old.as_ref())
            .map(|loc| {
                let base = format!("{}:{}", loc.file, loc.range.start_line);
                if let Some(branch) = branch {
                    format!("{base} [{branch}]")
                } else {
                    base
                }
            })
            .unwrap_or_default();
        let name = match (&change.old, &change.new) {
            (Some(old), Some(new)) if old.qualified_name != new.qualified_name => {
                format!("{} → {}", old.qualified_name, new.qualified_name)
            }
            _ => change.name.clone(),
        };
        let role = change
            .role
            .map(|role| format!(" [{}]", role.as_str()))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "  {:<8} {:<10} {:<40} {}{}",
            change.kind.as_str(),
            format!("container:{}", change.container_kind.as_str()),
            name,
            location,
            role
        );
        if let Some(origin) = change.attributes.get("origin").and_then(|v| v.as_object()) {
            if let (Some(before), Some(after)) = (
                origin.get("before").and_then(|v| v.as_str()),
                origin.get("after").and_then(|v| v.as_str()),
            ) {
                let _ = writeln!(out, "             origin       {before} → {after}");
            }
        }
    }
    if !response.control_changes.is_empty() {
        let _ = writeln!(out);
    }
    for change in &response.control_changes {
        let location = change.new.as_ref().or(change.old.as_ref());
        let mut place = location
            .map(|loc| format!("{}:{}", loc.file, loc.range.start_line))
            .unwrap_or_default();
        if let Some(loc) = location {
            if !loc.branch_path.is_empty() {
                place.push_str(&format!(" [{}]", loc.branch_path.join("/")));
            }
            if let Some(label) = &loc.label {
                place.push_str(&format!(" label={label}"));
            }
        }
        let _ = writeln!(
            out,
            "  {:<8} control:{:<10} {:<30} {}",
            change.kind.as_str(),
            change.control_kind.as_str(),
            change.expression,
            place
        );
        if change
            .attributes
            .get("ambiguous")
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
        {
            let reason = change
                .attributes
                .get("ambiguous_reason")
                .and_then(|value| value.as_str())
                .unwrap_or("ambiguous");
            let _ = writeln!(out, "             ambiguous: {reason}");
        }
    }
    if response.control_coverage.files_unsupported > 0 {
        let _ = writeln!(
            out,
            "  control coverage: {} changed file(s) in languages without a control extractor",
            response.control_coverage.files_unsupported
        );
    }
    if !response.warnings.is_empty() {
        let _ = writeln!(out);
    }
    for warning in &response.warnings {
        let _ = writeln!(out, "warning: {}: {}", warning.code, warning.message);
    }
    out
}

fn file_change_label(kind: sd_core::schema::FileChangeType) -> &'static str {
    use sd_core::schema::FileChangeType;
    match kind {
        FileChangeType::Add => "add",
        FileChangeType::Remove => "remove",
        FileChangeType::Rename => "rename",
        FileChangeType::Move => "move",
        FileChangeType::Modify => "modify",
    }
}
