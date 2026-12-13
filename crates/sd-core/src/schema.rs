use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{Language, SourceRange, SymbolKind};

pub const SCHEMA_VERSION: &str = "1.0";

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
        #[serde(default)]
        path: Option<String>,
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
    pub file_changes: Vec<FileChange>,
    pub dependency_changes: Vec<DependencyChange>,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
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
        grammars.insert("tsx".to_string(), "0.23.2".to_string());
        grammars.insert("python".to_string(), "0.25.0".to_string());
        grammars.insert("go".to_string(), "0.25.0".to_string());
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
pub struct Stats {
    pub files_changed: usize,
    pub lines_changed: usize,
    pub diff_hunks: usize,
    pub semantic_changes: usize,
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
    pub fn new(
        language: Language,
        mode: EffectiveMode,
        changes: Vec<Change>,
        file_changes: Vec<FileChange>,
        dependency_changes: Vec<DependencyChange>,
        stats: Stats,
        warnings: Vec<Warning>,
    ) -> Self {
        let summary = build_summary(changes.len(), stats.files_changed, stats.lines_changed);
        Self {
            schema_version: SCHEMA_VERSION.to_string(),
            engine: EngineInfo::current(),
            language: language.as_str().to_string(),
            mode,
            changes,
            file_changes,
            dependency_changes,
            summary,
            commit: None,
            stats,
            warnings,
        }
    }
}

pub fn build_summary(
    semantic_changes: usize,
    files_changed: usize,
    lines_changed: usize,
) -> String {
    let changes = if semantic_changes == 1 {
        "1 semantic change".to_string()
    } else {
        format!("{semantic_changes} semantic changes")
    };
    if semantic_changes == 0 {
        return format!(
            "No semantic changes across {} ({} lines changed)",
            files_label(files_changed),
            lines_changed
        );
    }
    format!(
        "{changes} across {} ({} lines changed)",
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
