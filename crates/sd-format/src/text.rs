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
    if !response.changes.is_empty() {
        let _ = writeln!(out);
    }
    for change in &response.changes {
        let location = change
            .new
            .as_ref()
            .or(change.old.as_ref())
            .map(|loc| format!("{}:{}", loc.file, loc.range.start_line))
            .unwrap_or_default();
        let name = match (&change.old, &change.new) {
            (Some(old), Some(new)) if old.qualified_name != new.qualified_name => {
                format!("{} → {}", old.qualified_name, new.qualified_name)
            }
            _ => change.name.clone(),
        };
        let _ = writeln!(
            out,
            "  {:<8} {:<10} {:<40} {}",
            change.kind.as_str(),
            change.symbol_kind.as_str(),
            name,
            location
        );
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
    }
    if !response.container_changes.is_empty() {
        let _ = writeln!(out);
    }
    for change in &response.container_changes {
        let location = change
            .new
            .as_ref()
            .or(change.old.as_ref())
            .map(|loc| format!("{}:{}", loc.file, loc.range.start_line))
            .unwrap_or_default();
        let name = match (&change.old, &change.new) {
            (Some(old), Some(new)) if old.qualified_name != new.qualified_name => {
                format!("{} → {}", old.qualified_name, new.qualified_name)
            }
            _ => change.name.clone(),
        };
        let _ = writeln!(
            out,
            "  {:<8} {:<10} {:<40} {}",
            change.kind.as_str(),
            format!("container:{}", change.container_kind.as_str()),
            name,
            location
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
    for warning in &response.warnings {
        let _ = writeln!(out, "warning: {}: {}", warning.code, warning.message);
    }
    out
}
