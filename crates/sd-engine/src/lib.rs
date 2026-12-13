use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;
use std::time::Instant;

use rayon::prelude::*;
use sd_core::matcher::{diff_symbols_with_containers, MatchContext};
use sd_core::model::{Container, Language, ParseQuality, Symbol};
use sd_core::pipeline::{build_response, line_stats, InputTimings};
use sd_core::schema::{
    DiffRequest, DiffResponse, EffectiveMode, Options, RequestSource, Stats, Timings, Warning,
};
use sd_git::{GitFilePair, GitRepo};

#[derive(Clone, Debug, Default)]
pub struct GitSpec {
    pub repo: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub revspec: Option<String>,
    pub staged: bool,
    pub base: Option<String>,
    pub merge_base: bool,
    pub paths: Vec<String>,
}

impl GitSpec {
    pub fn resolve(&self) -> Result<(String, String, bool), EngineError> {
        if let Some(base) = &self.base {
            if self.from.is_some() || self.to.is_some() || self.revspec.is_some() {
                return Err(EngineError::invalid(
                    "--base cannot be combined with --from, --to and a revision spec",
                    "Pass either --base, explicit --from/--to, or a range like main...HEAD.",
                ));
            }
            return Ok((
                base.clone(),
                if self.staged { "INDEX" } else { "WORKTREE" }.to_string(),
                true,
            ));
        }

        if self.staged {
            if self.revspec.is_some() || self.to.is_some() {
                return Err(EngineError::invalid(
                    "--staged cannot be combined with --to or a revision spec",
                    "Use --staged with an optional --from revision.",
                ));
            }
            return Ok((
                self.from.clone().unwrap_or_else(|| "HEAD".to_string()),
                "INDEX".to_string(),
                false,
            ));
        }

        if self.from.is_some() || self.to.is_some() {
            if self.revspec.is_some() {
                return Err(EngineError::invalid(
                    "use either --from/--to or a revision spec, not both",
                    "For example: cdiff main...HEAD, or cdiff --from main --to HEAD.",
                ));
            }
            return Ok((
                self.from.clone().unwrap_or_else(|| "HEAD".to_string()),
                self.to.clone().unwrap_or_else(|| "WORKTREE".to_string()),
                self.merge_base,
            ));
        }

        match self.revspec.as_deref() {
            Some(spec) if spec.contains("...") => {
                let (from, to) = split_range(spec, "...")?;
                Ok((from, to, true))
            }
            Some(spec) if spec.contains("..") => {
                let (from, to) = split_range(spec, "..")?;
                Ok((from, to, self.merge_base))
            }
            Some(spec) if !spec.is_empty() => {
                Ok((spec.to_string(), "WORKTREE".to_string(), self.merge_base))
            }
            Some(_) => Err(EngineError::invalid(
                "empty revision spec",
                "Use a revision such as HEAD, HEAD~1, main..HEAD, or main...HEAD.",
            )),
            None => Ok(("HEAD".to_string(), "WORKTREE".to_string(), self.merge_base)),
        }
    }
}

fn split_range(spec: &str, separator: &str) -> Result<(String, String), EngineError> {
    let Some((from, to)) = spec.split_once(separator) else {
        return Err(EngineError::invalid(
            format!("invalid revision range `{spec}`"),
            "Expected a range like main..HEAD or main...HEAD.",
        ));
    };
    if from.is_empty() || to.is_empty() {
        return Err(EngineError::invalid(
            format!("invalid revision range `{spec}`"),
            "Both sides of the range must be non-empty.",
        ));
    }
    Ok((from.to_string(), to.to_string()))
}

struct ParsedGitFile {
    language: Option<Language>,
    old_symbols: Vec<Symbol>,
    new_symbols: Vec<Symbol>,
    old_containers: Vec<Container>,
    new_containers: Vec<Container>,
    warnings: Vec<Warning>,
    degraded_files: Vec<String>,
    lines_changed: usize,
    diff_hunks: usize,
}

fn parse_git_pair(pair: &GitFilePair, options: &Options) -> ParsedGitFile {
    let display_path = pair
        .new_path
        .as_deref()
        .or(pair.old_path.as_deref())
        .unwrap_or("");
    let mut result = ParsedGitFile {
        language: None,
        old_symbols: Vec::new(),
        new_symbols: Vec::new(),
        old_containers: Vec::new(),
        new_containers: Vec::new(),
        warnings: Vec::new(),
        degraded_files: Vec::new(),
        lines_changed: 0,
        diff_hunks: 0,
    };

    let Some(language) = Language::from_extension(display_path) else {
        result.warnings.push(Warning {
            code: "unsupported_language".to_string(),
            message: format!("skipped {display_path}: unsupported file type"),
            file: Some(display_path.to_string()),
            symbol: None,
        });
        return result;
    };
    if pair.old_path.is_some() && pair.old_source.is_none() {
        result.warnings.push(Warning {
            code: "file_skipped".to_string(),
            message: format!("skipped {display_path}: old side is not readable UTF-8"),
            file: Some(display_path.to_string()),
            symbol: None,
        });
        return result;
    }
    if pair.new_path.is_some() && pair.new_source.is_none() {
        result.warnings.push(Warning {
            code: "file_skipped".to_string(),
            message: format!("skipped {display_path}: new side is not readable UTF-8"),
            file: Some(display_path.to_string()),
            symbol: None,
        });
        return result;
    }

    let old_path = pair.old_path.as_deref().unwrap_or(display_path);
    let new_path = pair.new_path.as_deref().unwrap_or(display_path);
    let old_source = pair.old_source.as_deref().unwrap_or("");
    let new_source = pair.new_source.as_deref().unwrap_or("");
    if old_source.len() > options.max_file_bytes || new_source.len() > options.max_file_bytes {
        result.warnings.push(Warning {
            code: "file_skipped".to_string(),
            message: format!(
                "skipped {display_path}: file exceeds the {} byte limit",
                options.max_file_bytes
            ),
            file: Some(display_path.to_string()),
            symbol: None,
        });
        return result;
    }

    // Parse both sides of one file in parallel. Across files, the outer
    // `par_iter` lets rayon fill all cores; nested work is stolen by the same
    // pool, so a single large file still uses more than one thread.
    let (old_unit, new_unit) = rayon::join(
        || {
            pair.old_source
                .as_deref()
                .map(|source| sd_lang::parse(language, old_path, source))
        },
        || {
            pair.new_source
                .as_deref()
                .map(|source| sd_lang::parse(language, new_path, source))
        },
    );

    result.language = Some(language);
    if let Some(unit) = old_unit {
        if unit.parse_quality == ParseQuality::Degraded {
            result.warnings.push(Warning::parse_degraded(old_path));
            result.degraded_files.push(old_path.to_string());
        }
        result.old_symbols = unit.symbols;
        result.old_containers = unit.containers;
    }
    if let Some(unit) = new_unit {
        if unit.parse_quality == ParseQuality::Degraded {
            result.warnings.push(Warning::parse_degraded(new_path));
            result.degraded_files.push(new_path.to_string());
        }
        result.new_symbols = unit.symbols;
        result.new_containers = unit.containers;
    }

    let (lines, hunks) = line_stats(old_source, new_source);
    result.lines_changed = lines;
    result.diff_hunks = hunks;
    result
}

pub struct Engine;

impl Engine {
    pub fn execute(request: DiffRequest) -> Result<DiffResponse, EngineError> {
        let options = request.options;
        match request.source {
            RequestSource::Inline {
                language,
                old,
                new,
                old_path,
                new_path,
            } => Self::diff_inline(
                language,
                &old,
                &new,
                old_path.as_deref(),
                new_path.as_deref(),
                &options,
            ),
            RequestSource::Git {
                repo,
                from,
                to,
                revspec,
                staged,
                base,
                merge_base,
                paths,
            } => {
                let spec = GitSpec {
                    repo,
                    from,
                    to,
                    revspec,
                    staged,
                    base,
                    merge_base,
                    paths,
                };
                Self::diff_git(&spec, &options)
            }
        }
    }

    pub fn diff_inline(
        language: Language,
        old_source: &str,
        new_source: &str,
        old_path: Option<&str>,
        new_path: Option<&str>,
        options: &Options,
    ) -> Result<DiffResponse, EngineError> {
        if old_source.len() > options.max_file_bytes {
            return Err(EngineError::file_too_large(
                "old input",
                old_source.len(),
                options.max_file_bytes,
            ));
        }
        if new_source.len() > options.max_file_bytes {
            return Err(EngineError::file_too_large(
                "new input",
                new_source.len(),
                options.max_file_bytes,
            ));
        }
        let fallback = default_path(language).to_string();
        let old_path = old_path.map(str::to_string).unwrap_or(fallback);
        let new_path = new_path
            .map(str::to_string)
            .unwrap_or_else(|| old_path.clone());
        let parse_start = Instant::now();
        let (old_unit, new_unit) = std::thread::scope(|scope| {
            let old = scope.spawn(|| sd_lang::parse(language, &old_path, old_source));
            let new = sd_lang::parse(language, &new_path, new_source);
            let old = old
                .join()
                .map_err(|_| EngineError::internal("old parser thread panicked"))?;
            Ok::<_, EngineError>((old, new))
        })?;
        let parse_ms = parse_start.elapsed().as_secs_f64() * 1000.0;
        Ok(build_response(
            &old_unit,
            &new_unit,
            old_source,
            new_source,
            options,
            InputTimings {
                load_ms: 0.0,
                parse_ms,
            },
        ))
    }

    pub fn diff_git(spec: &GitSpec, options: &Options) -> Result<DiffResponse, EngineError> {
        let (from, to, merge_base) = spec.resolve()?;
        let repo_path = if spec.repo.is_empty() {
            "."
        } else {
            spec.repo.as_str()
        };
        let git_repo = GitRepo::open(repo_path).map_err(EngineError::git)?;
        let load_start = Instant::now();
        let git_diff = git_repo
            .diff(&from, &to, merge_base, &spec.paths)
            .map_err(EngineError::git)?;
        let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;

        let parse_start = Instant::now();
        let parsed_files: Vec<ParsedGitFile> = git_diff
            .pairs
            .par_iter()
            .map(|pair| parse_git_pair(pair, options))
            .collect();

        let mut old_symbols = Vec::new();
        let mut new_symbols = Vec::new();
        let mut old_containers = Vec::new();
        let mut new_containers = Vec::new();
        let mut warnings: Vec<Warning> = git_diff
            .warnings
            .iter()
            .map(|message| Warning {
                code: "file_skipped".to_string(),
                message: message.clone(),
                file: None,
                symbol: None,
            })
            .collect();
        let mut languages: BTreeSet<&'static str> = BTreeSet::new();
        let mut first_language: Option<Language> = None;
        let mut degraded_files: BTreeSet<String> = BTreeSet::new();
        let mut files_changed = 0usize;
        let mut lines_changed = 0usize;
        let mut diff_hunks = 0usize;

        for parsed in parsed_files {
            if let Some(language) = parsed.language {
                files_changed += 1;
                languages.insert(language.as_str());
                if first_language.is_none() {
                    first_language = Some(language);
                }
            }
            warnings.extend(parsed.warnings);
            for file in parsed.degraded_files {
                degraded_files.insert(file);
            }
            old_symbols.extend(parsed.old_symbols);
            new_symbols.extend(parsed.new_symbols);
            old_containers.extend(parsed.old_containers);
            new_containers.extend(parsed.new_containers);
            lines_changed += parsed.lines_changed;
            diff_hunks += parsed.diff_hunks;
        }
        let parse_ms = parse_start.elapsed().as_secs_f64() * 1000.0;

        let mut context = MatchContext {
            file_changes: git_diff.file_changes.clone(),
            degraded_files: degraded_files.into_iter().collect(),
            ..Default::default()
        };
        for (old_path, new_path) in &git_diff.file_moves {
            context
                .file_moves
                .insert(old_path.clone(), new_path.clone());
        }

        let match_start = Instant::now();
        let result = diff_symbols_with_containers(
            &old_symbols,
            &new_symbols,
            &old_containers,
            &new_containers,
            options,
            &context,
        );
        let match_ms = match_start.elapsed().as_secs_f64() * 1000.0;

        let stats = Stats {
            files_changed,
            lines_changed,
            diff_hunks,
            semantic_changes: result.changes.len(),
            container_changes: result.container_changes.len(),
            latency_ms: load_ms + parse_ms + match_ms,
            timings: Some(Timings {
                load_ms: Some(load_ms),
                parse_ms: Some(parse_ms),
                match_ms: Some(match_ms),
                render_ms: Some(0.0),
            }),
            cache: None,
        };

        let language = first_language.unwrap_or(Language::TypeScript);
        let mut response = DiffResponse::new(
            language,
            EffectiveMode::Fast,
            result.changes,
            result.container_changes,
            result.file_changes,
            Vec::new(),
            stats,
            warnings,
        );
        if languages.len() > 1 {
            response.language = "mixed".to_string();
        }
        response.commit = git_diff.commit;
        Ok(response)
    }

    pub fn default_git_spec(repo: Option<String>) -> GitSpec {
        GitSpec {
            repo: repo.unwrap_or_else(|| ".".to_string()),
            ..Default::default()
        }
    }
}

fn default_path(language: Language) -> &'static str {
    match language {
        Language::TypeScript => "input.ts",
        Language::JavaScript => "input.js",
        Language::Tsx => "input.tsx",
        Language::Python => "input.py",
        Language::Go => "input.go",
        Language::Rust => "input.rs",
        Language::Php => "input.php",
        Language::C => "input.c",
        Language::Cpp => "input.cpp",
        Language::Zig => "input.zig",
        Language::Java => "input.java",
        Language::CSharp => "input.cs",
        Language::Swift => "input.swift",
        Language::Ruby => "input.rb",
        Language::Bash => "input.sh",
    }
}

#[derive(Clone, Debug)]
pub struct EngineError {
    code: &'static str,
    message: String,
    hint: Option<String>,
    status: u16,
}

impl EngineError {
    pub fn invalid(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            code: "INVALID_REQUEST",
            message: message.into(),
            hint: Some(hint.into()),
            status: 400,
        }
    }

    pub fn git(error: anyhow::Error) -> Self {
        let full = format!("{error:#}");
        let first_line = full
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("unknown git error");
        Self {
            code: "GIT_ERROR",
            message: format!("git error: {first_line}"),
            hint: Some(
                "Check the repository path, the revision names, and that the commit exists."
                    .to_string(),
            ),
            status: 422,
        }
    }

    pub fn file_too_large(what: &str, size: usize, limit: usize) -> Self {
        Self {
            code: "FILE_TOO_LARGE",
            message: format!("{what} is {size} bytes, above the {limit} byte limit"),
            hint: Some("Raise max_file_bytes or diff a smaller file.".to_string()),
            status: 413,
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            code: "INTERNAL_ERROR",
            message: message.into(),
            hint: None,
            status: 500,
        }
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn status(&self) -> u16 {
        self.status
    }

    pub fn hint(&self) -> Option<&str> {
        self.hint.as_deref()
    }

    pub fn exit_code(&self) -> i32 {
        match self.code {
            "INVALID_REQUEST" => 2,
            "FILE_TOO_LARGE" | "GIT_ERROR" => 3,
            _ => 4,
        }
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for EngineError {}

impl From<anyhow::Error> for EngineError {
    fn from(error: anyhow::Error) -> Self {
        Self::internal(format!("{error:#}"))
    }
}

pub fn language_from_str(value: &str) -> Result<Language, EngineError> {
    Language::from_str(value).map_err(|_| {
        EngineError::invalid(
            format!("unsupported language `{value}`"),
            "Use typescript, javascript, tsx, python, go, rust, php, c, cpp, zig, java, csharp, swift, ruby or bash.",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_head_vs_worktree() {
        let spec = GitSpec::default();
        assert_eq!(
            spec.resolve().unwrap(),
            ("HEAD".to_string(), "WORKTREE".to_string(), false)
        );
    }

    #[test]
    fn parses_three_dot_range_as_merge_base() {
        let spec = GitSpec {
            revspec: Some("main...feature".to_string()),
            ..Default::default()
        };
        assert_eq!(
            spec.resolve().unwrap(),
            ("main".to_string(), "feature".to_string(), true)
        );
    }

    #[test]
    fn staged_uses_index() {
        let spec = GitSpec {
            staged: true,
            ..Default::default()
        };
        assert_eq!(
            spec.resolve().unwrap(),
            ("HEAD".to_string(), "INDEX".to_string(), false)
        );
    }

    #[test]
    fn conflicting_base_and_range_is_rejected() {
        let spec = GitSpec {
            base: Some("main".to_string()),
            revspec: Some("a..b".to_string()),
            ..Default::default()
        };
        let error = spec.resolve().unwrap_err();
        assert_eq!(error.code(), "INVALID_REQUEST");
    }

    #[test]
    fn inline_mode_labels_each_side_with_its_own_path() {
        let old = "export function alpha(a: number) { return a * 2; }\n";
        let new = "export function beta(a: number) { const b = a; return b + 1; }\n";
        let response = Engine::diff_inline(
            Language::TypeScript,
            old,
            new,
            Some("src/old.ts"),
            Some("src/new.ts"),
            &Options::default(),
        )
        .unwrap();

        assert!(!response.changes.is_empty());
        for change in &response.changes {
            if let Some(location) = &change.old {
                assert_eq!(location.file, "src/old.ts", "{:?}", change.kind);
            }
            if let Some(location) = &change.new {
                assert_eq!(location.file, "src/new.ts", "{:?}", change.kind);
            }
        }
    }

    #[test]
    fn inline_mode_detects_a_file_rename() {
        let source = "export function keep(a: number) { return a; }\n";
        let response = Engine::diff_inline(
            Language::TypeScript,
            source,
            source,
            Some("src/old.ts"),
            Some("src/new.ts"),
            &Options::default(),
        )
        .unwrap();

        assert_eq!(response.file_changes.len(), 1);
        assert_eq!(
            response.file_changes[0].kind,
            sd_core::schema::FileChangeType::Rename
        );
        assert_eq!(
            response.file_changes[0].old_path.as_deref(),
            Some("src/old.ts")
        );
        assert_eq!(
            response.file_changes[0].new_path.as_deref(),
            Some("src/new.ts")
        );
    }

    #[test]
    fn legacy_single_path_still_defaults_both_sides() {
        let request: DiffRequest = serde_json::from_str(
            r#"{"source":{"type":"inline","language":"typescript","old":"","new":"","path":"src/api.ts"}}"#,
        )
        .unwrap();
        let RequestSource::Inline {
            old_path, new_path, ..
        } = request.source
        else {
            panic!("expected inline source");
        };
        assert_eq!(old_path.as_deref(), Some("src/api.ts"));
        assert_eq!(new_path, None);
    }
}
