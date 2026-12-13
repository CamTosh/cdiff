use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{ContainerKind, Language, SourceRange, SymbolKind};

pub const SCHEMA_VERSION: &str = "1.1";

#[derive(Clone, Debug, Deserialize)]
pub struct DiffRequest {
    pub source: RequestSource,
    #[serde(default)]
    pub options: Options,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum RequestSource {
    Inline {
        language: Language,
        old: String,
        new: String,
        /// Path of the old side. `path` is accepted as a legacy alias.
        #[serde(default, alias = "path")]
        old_path: Option<String>,
        /// Path of the new side. Defaults to `old_path` when omitted.
        #[serde(default)]
        new_path: Option<String>,
    },
    Git {
        repo: String,
        #[serde(default)]
        from: Option<String>,
        #[serde(default)]
        to: Option<String>,
        #[serde(default)]
        revspec: Option<String>,
        #[serde(default)]
        staged: bool,
        #[serde(default)]
        base: Option<String>,
        #[serde(default)]
        merge_base: bool,
        #[serde(default)]
        paths: Vec<String>,
    },
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Fast,
    Deep,
    Auto,
}

impl Mode {
    pub fn effective(self, _changed_files: usize) -> EffectiveMode {
        // Deep/auto are placeholders until whole-repo indexing lands.
        EffectiveMode::Fast
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum EffectiveMode {
    Fast,
    Deep,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct Options {
    pub mode: Mode,
    pub min_confidence: f64,
    pub include_local_renames: bool,
    pub include_generated: bool,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub public_only: bool,
    pub max_file_bytes: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            mode: Mode::Fast,
            min_confidence: 0.70,
            include_local_renames: false,
            include_generated: false,
            include: Vec::new(),
            exclude: Vec::new(),
            public_only: false,
            max_file_bytes: 2 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct DiffResponse {
    pub schema_version: String,
    pub engine: EngineInfo,
    pub language: String,
    pub mode: EffectiveMode,
    pub changes: Vec<Change>,
    pub container_changes: Vec<ContainerChange>,
    pub file_changes: Vec<FileChange>,
    pub dependency_changes: Vec<DependencyChange>,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    pub counts: ChangeCounts,
    pub risk: Risk,
    pub stats: Stats,
    pub warnings: Vec<Warning>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EngineInfo {
    pub name: String,
    pub version: String,
    pub grammars: BTreeMap<String, String>,
}

impl EngineInfo {
    pub fn current() -> Self {
        let mut grammars = BTreeMap::new();
        grammars.insert("typescript".to_string(), "0.23.2".to_string());
        grammars.insert("javascript".to_string(), "0.25.0".to_string());
        grammars.insert("tsx".to_string(), "0.23.2".to_string());
        grammars.insert("python".to_string(), "0.25.0".to_string());
        grammars.insert("go".to_string(), "0.25.0".to_string());
        grammars.insert("rust".to_string(), "0.24.2".to_string());
        grammars.insert("php".to_string(), "0.25.2".to_string());
        grammars.insert("c".to_string(), "0.24.2".to_string());
        grammars.insert("cpp".to_string(), "0.23.4".to_string());
        grammars.insert("zig".to_string(), "1.1.2".to_string());
        grammars.insert("java".to_string(), "0.23.5".to_string());
        grammars.insert("csharp".to_string(), "0.24.0".to_string());
        grammars.insert("swift".to_string(), "0.7.4".to_string());
        grammars.insert("ruby".to_string(), "0.23.1".to_string());
        grammars.insert("bash".to_string(), "0.25.1".to_string());
        Self {
            name: "cdiff".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            grammars,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Change {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: ChangeType,
    pub symbol_kind: SymbolKind,
    pub name: String,
    pub old: Option<Location>,
    pub new: Option<Location>,
    pub confidence: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence_bucket: Option<ConfidenceBucket>,
    pub evidence: Vec<String>,
    pub attributes: BTreeMap<String, Value>,
}

/// A structural change to a container: a Rust `impl`/`trait` block, a
/// namespace/module or a Swift extension. Containers are reported separately
/// from declarations because moving a container moves all of its children;
/// the children are not repeated as ordinary changes.
#[derive(Clone, Debug, Serialize)]
pub struct ContainerChange {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: ChangeType,
    pub container_kind: ContainerKind,
    pub name: String,
    pub old: Option<Location>,
    pub new: Option<Location>,
    pub confidence: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence_bucket: Option<ConfidenceBucket>,
    pub evidence: Vec<String>,
    pub attributes: BTreeMap<String, Value>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChangeType {
    Add,
    Remove,
    Rename,
    Move,
    Modify,
}

impl ChangeType {
    pub fn as_str(self) -> &'static str {
        match self {
            ChangeType::Add => "add",
            ChangeType::Remove => "remove",
            ChangeType::Rename => "rename",
            ChangeType::Move => "move",
            ChangeType::Modify => "modify",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ConfidenceBucket {
    High,
    Medium,
    Low,
}

impl ConfidenceBucket {
    pub fn from_score(score: f64) -> Self {
        if score >= 0.90 {
            Self::High
        } else if score >= 0.70 {
            Self::Medium
        } else {
            Self::Low
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Location {
    pub file: String,
    pub qualified_name: String,
    pub range: SourceRange,
}

#[derive(Clone, Debug, Serialize)]
pub struct FileChange {
    #[serde(rename = "type")]
    pub kind: FileChangeType,
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub confidence: f64,
    pub attributes: BTreeMap<String, Value>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FileChangeType {
    Add,
    Remove,
    Rename,
    Move,
}

#[derive(Clone, Debug, Serialize)]
pub struct DependencyChange {
    pub file: String,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ChangeCounts {
    pub add: usize,
    pub remove: usize,
    pub rename: usize,
    pub moved: usize,
    pub modify: usize,
    pub breaking: usize,
    /// Number of container changes; counted separately from symbol changes.
    pub containers: usize,
}

impl ChangeCounts {
    pub fn from_changes(changes: &[Change]) -> Self {
        let mut counts = Self::default();
        for change in changes {
            match change.kind {
                ChangeType::Add => counts.add += 1,
                ChangeType::Remove => counts.remove += 1,
                ChangeType::Rename => counts.rename += 1,
                ChangeType::Move => counts.moved += 1,
                ChangeType::Modify => counts.modify += 1,
            }
            if change
                .attributes
                .get("breaking")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                counts.breaking += 1;
            }
        }
        counts
    }

    pub fn with_containers(mut self, container_changes: &[ContainerChange]) -> Self {
        self.containers = container_changes.len();
        self
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RiskLevel {
    Low,
    Medium,
    High,
}

impl RiskLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            RiskLevel::Low => "low",
            RiskLevel::Medium => "medium",
            RiskLevel::High => "high",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Risk {
    pub level: RiskLevel,
    pub reasons: Vec<String>,
}

impl Risk {
    pub fn assess(
        counts: &ChangeCounts,
        changes: &[Change],
        container_changes: &[ContainerChange],
        warnings: &[Warning],
    ) -> Self {
        let mut reasons = Vec::new();
        let mut high = false;
        let mut medium = false;

        if counts.breaking > 0 {
            high = true;
            reasons.push("breaking_public_change".to_string());
        }
        if container_changes.iter().any(|change| {
            change
                .attributes
                .get("breaking")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        }) {
            high = true;
            reasons.push("breaking_public_container_change".to_string());
        }
        if warnings
            .iter()
            .any(|warning| warning.code == "parse_degraded")
        {
            high = true;
            reasons.push("parse_degraded".to_string());
        }
        if changes.iter().any(|change| {
            change
                .attributes
                .get("ambiguous")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        }) {
            medium = true;
            reasons.push("ambiguous_candidates".to_string());
        }
        if changes.iter().any(|change| change.confidence < 0.85) {
            medium = true;
            reasons.push("low_confidence_matches".to_string());
        }

        let level = if high {
            RiskLevel::High
        } else if medium {
            RiskLevel::Medium
        } else {
            RiskLevel::Low
        };
        if reasons.is_empty() {
            reasons.push(if changes.is_empty() && container_changes.is_empty() {
                "no_semantic_changes".to_string()
            } else {
                "no_high_risk_evidence".to_string()
            });
        }
        reasons.sort();
        reasons.dedup();
        Self { level, reasons }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Stats {
    pub files_changed: usize,
    pub lines_changed: usize,
    pub diff_hunks: usize,
    pub semantic_changes: usize,
    pub container_changes: usize,
    pub latency_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timings: Option<Timings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache: Option<CacheStats>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Timings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parse_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub match_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub render_ms: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CacheStats {
    pub hit: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<usize>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Warning {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

impl Warning {
    pub fn parse_degraded(file: &str) -> Self {
        Self {
            code: "parse_degraded".to_string(),
            message: format!("tree-sitter reported syntax errors in {file}; semantic matches are capped to medium confidence"),
            file: Some(file.to_string()),
            symbol: None,
        }
    }
}

impl DiffResponse {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        language: Language,
        mode: EffectiveMode,
        changes: Vec<Change>,
        container_changes: Vec<ContainerChange>,
        file_changes: Vec<FileChange>,
        dependency_changes: Vec<DependencyChange>,
        mut stats: Stats,
        warnings: Vec<Warning>,
    ) -> Self {
        stats.container_changes = container_changes.len();
        let summary = build_summary(
            changes.len(),
            container_changes.len(),
            stats.files_changed,
            stats.lines_changed,
        );
        let counts = ChangeCounts::from_changes(&changes).with_containers(&container_changes);
        let risk = Risk::assess(&counts, &changes, &container_changes, &warnings);
        Self {
            schema_version: SCHEMA_VERSION.to_string(),
            engine: EngineInfo::current(),
            language: language.as_str().to_string(),
            mode,
            changes,
            container_changes,
            file_changes,
            dependency_changes,
            summary,
            commit: None,
            counts,
            risk,
            stats,
            warnings,
        }
    }
}

pub fn build_summary(
    semantic_changes: usize,
    container_changes: usize,
    files_changed: usize,
    lines_changed: usize,
) -> String {
    let mut parts = Vec::new();
    if semantic_changes > 0 {
        parts.push(if semantic_changes == 1 {
            "1 semantic change".to_string()
        } else {
            format!("{semantic_changes} semantic changes")
        });
    }
    if container_changes > 0 {
        parts.push(if container_changes == 1 {
            "1 container change".to_string()
        } else {
            format!("{container_changes} container changes")
        });
    }
    if parts.is_empty() {
        return format!(
            "No semantic changes across {} ({} lines changed)",
            files_label(files_changed),
            lines_changed
        );
    }
    format!(
        "{} across {} ({} lines changed)",
        parts.join(", "),
        files_label(files_changed),
        lines_changed
    )
}

fn files_label(files: usize) -> String {
    if files == 1 {
        "1 file".to_string()
    } else {
        format!("{files} files")
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ErrorResponse {
    pub error: ErrorBody,
}

#[derive(Clone, Debug, Serialize)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl ErrorResponse {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            error: ErrorBody {
                code: code.into(),
                message: message.into(),
                details: None,
            },
        }
    }
}
