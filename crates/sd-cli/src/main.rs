use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use clap::{Args, Parser, Subcommand, ValueEnum};
use sd_core::model::{Language, SymbolKind};
use sd_core::schema::EngineInfo;
use sd_core::schema::{
    Detail, DiffRequest, DiffResponse, GroupBy, ImpactMode, Options, RequestSource, SCHEMA_VERSION,
};
use sd_engine::{Engine, EngineError, GitSpec};
use sd_format::{render, render_refs, Format};

const AFTER_HELP: &str = "\
Examples:
  cdiff                                  diff HEAD against the working tree
  cdiff --staged                         diff HEAD against the index
  cdiff HEAD~1                           diff HEAD~1 against the working tree
  cdiff main...HEAD                      diff the PR merge base against HEAD
  cdiff --base origin/main -- src/       diff a PR, restricted to src/
  cdiff --old a.ts --new b.ts            diff two files
  cdiff --stat                           cheap manifest, no parsing
  cdiff --format toon                    compact output for an agent
  cdiff --format text                    human-readable output
  cdiff --format json --pretty           pretty JSON
  cdiff --impact off --no-snippets       smallest semantic response
  cdiff --baseline                       record a worktree baseline tree id
  cdiff --baseline <tree>                diff only the edits after a baseline
  cdiff refs getUser                     who uses a symbol before editing it

Exit codes:
  0  success
  1  --fail-on condition matched
  2  invalid usage or request
  3  git or file access error (including a file above --max-file-bytes)
  4  internal error
  5  unexpected output error

Output is stdout-only, never interactive and never paged. Semantic output is
bounded by --limit (default 100), --snippet-lines and --max-hunks; every
truncation is reported in the response. The default reference check is
--impact indexed (whole tree, code vs comment/string/doc); --impact repo is the
cheaper plain textual scan.";

#[derive(Parser, Debug)]
#[command(
    name = "cdiff",
    version,
    about = "Semantic code diff",
    long_about = "Semantic diff for TypeScript/JavaScript/TSX, Python, Go, Rust, PHP, C, C++, Zig, Java, C#, Swift, Ruby, Bash, JSON, YAML, TOML, Markdown and SQL.\n\nIt compares two revisions, or two files, and reports symbol-level changes (rename, move, modify, add, remove) instead of a line patch, with changed-line snippets and reference checks.",
    after_help = AFTER_HELP,
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    diff: DiffArgs,
}

#[derive(Subcommand, Debug)]
#[allow(clippy::large_enum_variant)]
enum Command {
    /// Compare two files, or two revisions of a git repository.
    Diff(DiffArgs),
    /// Find references to a symbol before editing it (whole-repo lexical index).
    Refs(RefsArgs),
    /// Internal JSON request/response protocol used by the HTTP API.
    Rpc(RpcArgs),
    /// Print engine and grammar versions.
    Version(VersionArgs),
}

#[derive(Args, Debug)]
struct DiffArgs {
    /// Revision spec: <rev>, <from>..<to>, or <from>...<to>. Defaults to HEAD..WORKTREE.
    #[arg(value_name = "REVSPEC", num_args = 0..=2)]
    revspec: Vec<String>,

    /// Optional path filters, after `--`, as in `git diff -- <path>...`.
    #[arg(last = true, value_name = "PATH")]
    paths: Vec<String>,

    /// Old file path (file mode).
    #[arg(long)]
    old: Option<PathBuf>,

    /// New file path (file mode).
    #[arg(long)]
    new: Option<PathBuf>,

    /// Language: typescript, javascript, tsx, python, go, rust, php, c, cpp, zig, java, csharp, swift, ruby, bash, json, yaml, toml, sql, markdown.
    #[arg(long)]
    language: Option<String>,

    /// Repository path (git mode). Defaults to the current directory.
    #[arg(long)]
    repo: Option<PathBuf>,

    /// Old revision (git mode).
    #[arg(long)]
    from: Option<String>,

    /// New revision (git mode): a revision, WORKTREE or INDEX.
    #[arg(long)]
    to: Option<String>,

    /// Compare the staged index to `from` (default HEAD).
    #[arg(long, alias = "cached")]
    staged: bool,

    /// Compare merge-base(<base>, HEAD) to the worktree (or index with --staged).
    #[arg(long)]
    base: Option<String>,

    /// Compare merge-base(from, to) to `to`.
    #[arg(long)]
    merge_base: bool,

    /// Output format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Json)]
    format: OutputFormat,

    /// Pretty-print JSON.
    #[arg(long)]
    pretty: bool,

    /// Minimum confidence for fuzzy matches.
    #[arg(long)]
    min_confidence: Option<f64>,

    /// Only include changes to public symbols.
    #[arg(long)]
    public_only: bool,

    /// Only include these symbol kinds (comma-separated or repeated).
    #[arg(long, value_delimiter = ',', value_name = "KIND")]
    kind: Vec<String>,

    /// Exclude these symbol kinds (comma-separated or repeated).
    #[arg(long = "exclude-kind", value_delimiter = ',', value_name = "KIND")]
    exclude_kind: Vec<String>,

    /// Analyze generated files (lockfiles, build output) instead of skipping
    /// them.
    #[arg(long)]
    include_generated: bool,

    /// Cheap manifest: file list and insertion/deletion counts, no parsing.
    #[arg(long, alias = "manifest")]
    stat: bool,

    /// Response detail: manifest (same as --stat), summary (no snippets or
    /// impact) or full.
    #[arg(long, value_enum)]
    detail: Option<DetailArg>,

    /// Do not attach changed-line snippets.
    #[arg(long)]
    no_snippets: bool,

    /// Maximum changed lines shown per side of one hunk (0 = unlimited).
    #[arg(long, default_value_t = 4)]
    snippet_lines: usize,

    /// Maximum hunks attached to one change (0 = unlimited).
    #[arg(long, default_value_t = 8)]
    max_hunks: usize,

    /// Maximum bytes per file side before the file is skipped and reported.
    #[arg(long, default_value_t = 2 * 1024 * 1024)]
    max_file_bytes: usize,

    /// Reference check scope: indexed (default; whole tree, code vs
    /// comment/string/doc), repo (whole tree, plain textual scan), changed, or
    /// off.
    #[arg(long, value_enum, default_value_t = ImpactArg::Indexed)]
    impact: ImpactArg,

    /// Maximum reference sites reported per change.
    #[arg(long, default_value_t = 3)]
    impact_sites: usize,

    /// Zero-based offset into changes and container_changes.
    #[arg(long, default_value_t = 0)]
    offset: usize,

    /// Page size for changes and container_changes (0 = unlimited).
    #[arg(long, default_value_t = 100)]
    limit: usize,

    /// Primary grouping for --detail digest aggregates.
    #[arg(long, value_enum, default_value_t = GroupByArg::File)]
    group_by: GroupByArg,

    /// Restrict the diff to a path and report the excluded file count.
    #[arg(long, value_name = "PATH")]
    scope: Vec<String>,

    /// Exit 1 when the condition matches (after printing the response).
    #[arg(long, value_enum)]
    fail_on: Option<FailOn>,

    /// Record a baseline tree object, or compare against one. With no value,
    /// prints a tree id for the current working tree without touching refs or
    /// the index. With a tree id, diffs that baseline against the current
    /// working tree (including untracked files).
    #[arg(long, value_name = "TREE", num_args = 0..=1)]
    baseline: Option<Option<String>>,
}

#[derive(Args, Debug)]
struct RefsArgs {
    /// Symbol to look up, for example `getUser` or `User.fetch`.
    #[arg(value_name = "SYMBOL")]
    symbol: String,

    /// Repository path. Defaults to the current directory.
    #[arg(long)]
    repo: Option<PathBuf>,

    /// Output format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Json)]
    format: OutputFormat,

    /// Pretty-print JSON.
    #[arg(long)]
    pretty: bool,

    /// Maximum reference sites reported (0 = unlimited).
    #[arg(long, default_value_t = 20)]
    sites: usize,

    /// Qualify an unqualified symbol with a container, for example
    /// `--container Store` for `refs cookie`.
    #[arg(long, value_name = "TYPE")]
    container: Option<String>,
}

#[derive(Args, Debug)]
struct RpcArgs {
    /// Request file, or `-` for stdin.
    #[arg(long, default_value = "-")]
    request: String,
}

#[derive(Args, Debug)]
struct VersionArgs {
    /// Output JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum OutputFormat {
    Json,
    #[value(alias = "agent")]
    Toon,
    Text,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum DetailArg {
    Manifest,
    Summary,
    Digest,
    Full,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum GroupByArg {
    File,
    Role,
    Kind,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ImpactArg {
    Off,
    Changed,
    /// Whole-repo lexical index: discovers candidates with git grep, then
    /// classifies code vs comment/string/doc occurrences.
    Indexed,
    /// Whole-repo plain textual scan (method text_scan).
    Repo,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum FailOn {
    Changes,
    Breaking,
    /// Any source file that was skipped, unreadable or degraded.
    Unparsed,
    /// A rename/removal still has references on the compared tree.
    StaleRefs,
}

impl From<DetailArg> for Detail {
    fn from(value: DetailArg) -> Self {
        match value {
            DetailArg::Manifest => Detail::Manifest,
            DetailArg::Summary => Detail::Summary,
            DetailArg::Digest => Detail::Digest,
            DetailArg::Full => Detail::Full,
        }
    }
}

impl From<GroupByArg> for GroupBy {
    fn from(value: GroupByArg) -> Self {
        match value {
            GroupByArg::File => GroupBy::File,
            GroupByArg::Role => GroupBy::Role,
            GroupByArg::Kind => GroupBy::Kind,
        }
    }
}

impl From<ImpactArg> for ImpactMode {
    fn from(value: ImpactArg) -> Self {
        match value {
            ImpactArg::Off => ImpactMode::Off,
            ImpactArg::Changed => ImpactMode::Changed,
            ImpactArg::Indexed => ImpactMode::Indexed,
            ImpactArg::Repo => ImpactMode::Repo,
        }
    }
}

impl From<OutputFormat> for Format {
    fn from(value: OutputFormat) -> Self {
        match value {
            OutputFormat::Json => Format::Json,
            OutputFormat::Toon => Format::Toon,
            OutputFormat::Text => Format::Text,
        }
    }
}

#[derive(Debug)]
struct CliError {
    message: String,
    hint: Option<String>,
    exit_code: i32,
}

impl CliError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            hint: None,
            exit_code: 2,
        }
    }

    fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    fn with_code(mut self, exit_code: i32) -> Self {
        self.exit_code = exit_code;
        self
    }

    fn file(message: impl Into<String>) -> Self {
        Self::new(message).with_code(3)
    }

    fn output(message: impl Into<String>) -> Self {
        Self::new(message).with_code(5)
    }

    fn from_engine(error: EngineError) -> Self {
        Self {
            message: error.to_string(),
            hint: error.hint().map(str::to_string),
            exit_code: error.exit_code(),
        }
    }
}

fn main() {
    match run() {
        Ok(()) => {}
        Err(error) => {
            eprintln!("cdiff: {}", error.message);
            if let Some(hint) = &error.hint {
                eprintln!("hint: {hint}");
            }
            std::process::exit(error.exit_code);
        }
    }
}

fn run() -> Result<(), CliError> {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Diff(args)) => run_diff(args),
        Some(Command::Refs(args)) => run_refs(args),
        Some(Command::Rpc(args)) => run_rpc(args),
        Some(Command::Version(args)) => run_version(args),
        None => run_diff(cli.diff),
    }
}

fn run_diff(args: DiffArgs) -> Result<(), CliError> {
    if args.baseline.is_some() {
        return run_baseline(args);
    }
    let fail_on = args.fail_on;
    let request = build_request(&args, build_options(&args)?)?;
    let response = Engine::execute(request).map_err(CliError::from_engine)?;
    finish_response(response, fail_on, args.format, args.pretty)
}

/// Record a worktree baseline, or diff a recorded baseline against the current
/// working tree.
///
/// A baseline is a tree object, not a ref and not an index update. With a
/// value, the current working tree is snapshotted as a second tree and diffed
/// against the first, so untracked files are compared like tracked ones.
fn run_baseline(args: DiffArgs) -> Result<(), CliError> {
    let repo = args
        .repo
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| ".".to_string());
    let from = args
        .baseline
        .as_ref()
        .and_then(|value| value.as_ref())
        .cloned();

    let Some(from) = from else {
        reject_baseline_conflicts(&args, false)?;
        let tree = Engine::snapshot_worktree(Some(&repo)).map_err(CliError::from_engine)?;
        return write_stdout(&tree);
    };
    if from.trim().is_empty() {
        return Err(CliError::new("--baseline requires a non-empty tree id")
            .with_hint("Omit the value to record a baseline, or pass a tree id."));
    }
    reject_baseline_conflicts(&args, true)?;

    let to = Engine::snapshot_worktree(Some(&repo)).map_err(CliError::from_engine)?;
    let mut paths = args.paths.clone();
    paths.extend(args.scope.iter().cloned());
    let request = DiffRequest {
        source: RequestSource::Git {
            repo,
            from: Some(from),
            to: Some(to),
            revspec: None,
            staged: false,
            base: None,
            merge_base: false,
            paths,
        },
        options: build_options(&args)?,
    };
    let response = Engine::execute(request).map_err(CliError::from_engine)?;
    finish_response(response, args.fail_on, args.format, args.pretty)
}

fn reject_baseline_conflicts(args: &DiffArgs, comparing: bool) -> Result<(), CliError> {
    if args.old.is_some() || args.new.is_some() {
        return Err(
            CliError::new("--baseline cannot be combined with --old/--new")
                .with_hint("Use either a git baseline or file mode."),
        );
    }
    if args.staged
        || args.from.is_some()
        || args.to.is_some()
        || !args.revspec.is_empty()
        || args.base.is_some()
        || args.merge_base
    {
        return Err(CliError::new(
            "--baseline selects its own range and cannot be combined with a revision, --from/--to, --base, --merge-base or --staged",
        )
        .with_hint("Run `cdiff --baseline` to record one, then `cdiff --baseline <tree>`."));
    }
    if !comparing && (!args.paths.is_empty() || !args.scope.is_empty()) {
        return Err(CliError::new(
            "--baseline without a value only records a tree; it does not diff",
        )
        .with_hint("Pass the recorded tree id to diff it: `cdiff --baseline <tree> -- <path>`."));
    }
    Ok(())
}

fn run_refs(args: RefsArgs) -> Result<(), CliError> {
    let repo = args.repo.as_ref().map(|path| path.display().to_string());
    let symbol = qualify_ref_symbol(&args.symbol, args.container.as_deref())?;
    let response =
        Engine::refs(&symbol, repo.as_deref(), args.sites).map_err(CliError::from_engine)?;
    let rendered = render_refs(&response, args.format.into(), args.pretty).map_err(|error| {
        CliError::new(format!("failed to render output: {error:#}")).with_code(4)
    })?;
    write_stdout(&rendered)
}

fn qualify_ref_symbol(symbol: &str, container: Option<&str>) -> Result<String, CliError> {
    let Some(container) = container.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(symbol.to_string());
    };
    if symbol.contains('.') {
        return Err(CliError::new(
            "--container cannot be combined with an already-qualified symbol",
        )
        .with_hint("Use either `refs Type.member` or `refs member --container Type`."));
    }
    Ok(format!("{container}.{symbol}"))
}

fn finish_response(
    response: DiffResponse,
    fail_on: Option<FailOn>,
    format: OutputFormat,
    pretty: bool,
) -> Result<(), CliError> {
    if matches!(
        fail_on,
        Some(FailOn::Breaking | FailOn::Unparsed | FailOn::StaleRefs)
    ) && response.detail == Detail::Manifest
    {
        return Err(CliError::new(
            "this --fail-on condition cannot be used with a manifest response",
        )
        .with_hint("Drop --stat/--detail manifest so semantic analysis runs."));
    }
    if matches!(fail_on, Some(FailOn::StaleRefs))
        && response.changes.iter().any(|change| {
            change
                .impact
                .as_ref()
                .map(|impact| impact.status == sd_core::schema::ImpactStatus::NotChecked)
                .unwrap_or(false)
        })
    {
        return Err(
            CliError::new("--fail-on stale-refs needs a reference check")
                .with_hint("Use --impact indexed, repo or changed instead of --impact off."),
        );
    }
    let failed = match fail_on {
        Some(FailOn::Changes) => {
            response.stats.semantic_changes > 0
                || response.stats.container_changes > 0
                || response.stats.file_changes > 0
        }
        Some(FailOn::Breaking) => response.counts.breaking > 0,
        Some(FailOn::Unparsed) => {
            response.coverage.files_skipped > response.coverage.generated_files
                || response.coverage.files_degraded > 0
        }
        Some(FailOn::StaleRefs) => response.changes.iter().any(|change| {
            // Keep the hard gate conservative: renames only. Removals of
            // common fields produce lexical `.name` matches on unrelated
            // objects (`result`, `cookie`), and cross-parent moves are paired
            // heuristically (`fieldId -> name` in a removed interface). Both
            // are reported with impact but do not fail CI.
            change.kind == sd_core::schema::ChangeType::Rename
                && !change
                    .attributes
                    .get("ambiguous")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false)
                && !change
                    .evidence
                    .iter()
                    .any(|evidence| evidence == "parse_degraded")
                && change.impact.as_ref().is_some_and(|impact| {
                    impact.kind == sd_core::schema::ImpactKind::StaleReferences
                        && impact.status == sd_core::schema::ImpactStatus::ReferencesFound
                })
        }),
        None => false,
    };
    let rendered = render(&response, format.into(), pretty).map_err(|error| {
        CliError::new(format!("failed to render output: {error:#}")).with_code(4)
    })?;
    write_stdout(&rendered)?;
    if failed {
        std::process::exit(1);
    }
    Ok(())
}

fn build_request(args: &DiffArgs, options: Options) -> Result<DiffRequest, CliError> {
    let file_mode = args.old.is_some() || args.new.is_some();
    if file_mode {
        if args.repo.is_some()
            || !args.revspec.is_empty()
            || args.staged
            || args.base.is_some()
            || args.from.is_some()
            || args.to.is_some()
            || args.merge_base
            || !args.paths.is_empty()
            || !args.scope.is_empty()
        {
            return Err(CliError::new(
                "--old/--new cannot be combined with git options or path filters",
            )
            .with_hint("Use either file mode (--old/--new) or git mode."));
        }
        let old_path = args.old.as_ref().ok_or_else(|| {
            CliError::new("--new requires --old").with_hint("Pass both --old and --new.")
        })?;
        let new_path = args.new.as_ref().ok_or_else(|| {
            CliError::new("--old requires --new").with_hint("Pass both --old and --new.")
        })?;
        let old_source = read_text(old_path, options.max_file_bytes)?;
        let new_source = read_text(new_path, options.max_file_bytes)?;
        let language = resolve_language(args.language.as_deref(), Some(old_path), Some(new_path))?;
        return Ok(DiffRequest {
            source: RequestSource::Inline {
                language,
                old: old_source,
                new: new_source,
                old_path: Some(old_path.display().to_string()),
                new_path: Some(new_path.display().to_string()),
            },
            options,
        });
    }

    let (from, to, revspec) = match args.revspec.as_slice() {
        [] => (args.from.clone(), args.to.clone(), None),
        [one] => (args.from.clone(), args.to.clone(), Some(one.clone())),
        [first, second] => (Some(first.clone()), Some(second.clone()), None),
        _ => {
            return Err(CliError::new("expected at most two revision arguments")
                .with_hint("Use one revision, A..B, or A...B."))
        }
    };

    let repo = args
        .repo
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| ".".to_string());
    let mut paths = args.paths.clone();
    paths.extend(args.scope.iter().cloned());

    Ok(DiffRequest {
        source: RequestSource::Git {
            repo,
            from,
            to,
            revspec,
            staged: args.staged,
            base: args.base.clone(),
            merge_base: args.merge_base,
            paths,
        },
        options,
    })
}

fn build_options(args: &DiffArgs) -> Result<Options, CliError> {
    let mut options = Options::default();
    if let Some(min_confidence) = args.min_confidence {
        options.min_confidence = min_confidence.clamp(0.0, 1.0);
    }
    options.public_only = args.public_only;
    options.kinds = parse_kinds(&args.kind)?;
    options.exclude_kinds = parse_kinds(&args.exclude_kind)?;
    options.include_generated = args.include_generated;
    options.group_by = args.group_by.into();
    if args.stat {
        options.detail = Detail::Manifest;
    } else if let Some(detail) = args.detail {
        options.detail = detail.into();
    }
    options.snippets = !args.no_snippets;
    options.snippet_lines = args.snippet_lines;
    options.max_hunks = args.max_hunks;
    options.max_file_bytes = args.max_file_bytes;
    options.impact = args.impact.into();
    options.impact_sites = args.impact_sites;
    options.offset = args.offset;
    options.limit = args.limit;
    Ok(options)
}

fn parse_kinds(values: &[String]) -> Result<Vec<SymbolKind>, CliError> {
    sd_core::model::parse_symbol_kinds(values).map_err(|message| {
        CliError::new(message).with_hint(
            "Use function, method, class, interface, type, struct, enum, const, var, module, field or macro.",
        )
    })
}

fn resolve_language(
    explicit: Option<&str>,
    old_path: Option<&Path>,
    new_path: Option<&Path>,
) -> Result<Language, CliError> {
    if let Some(explicit) = explicit {
        return Language::from_str(explicit).map_err(|_| {
            CliError::new(format!("unsupported language `{explicit}`")).with_hint(
                "Use typescript, javascript, tsx, python, go, rust, php, c, cpp, zig, java, csharp, swift, ruby, bash, json, yaml, toml, sql or markdown.",
            )
        });
    }
    for path in [old_path, new_path].into_iter().flatten() {
        if let Some(language) = path.to_str().and_then(Language::from_extension) {
            return Ok(language);
        }
    }
    Err(
        CliError::new("cannot infer the language from the file extension").with_hint(
            "Pass --language typescript|javascript|tsx|python|go|rust|php|c|cpp|zig|java|csharp|swift|ruby|bash|json|yaml|toml|sql|markdown.",
        ),
    )
}

fn read_text(path: &Path, max_bytes: usize) -> Result<String, CliError> {
    let metadata = fs::metadata(path).map_err(|error| {
        CliError::file(format!("cannot read {}: {error}", path.display()))
            .with_hint("Check the path and that the file is readable UTF-8.")
    })?;
    if metadata.len() as usize > max_bytes {
        return Err(CliError::file(format!(
            "{} is {} bytes, above the {} byte limit",
            path.display(),
            metadata.len(),
            max_bytes
        ))
        .with_hint("Raise --max-file-bytes or diff a smaller file."));
    }
    fs::read_to_string(path).map_err(|error| {
        CliError::file(format!("cannot read {}: {error}", path.display()))
            .with_hint("Check the path and that the file is readable UTF-8.")
    })
}

fn run_rpc(args: RpcArgs) -> Result<(), CliError> {
    let input = if args.request == "-" {
        let mut input = String::new();
        io::stdin()
            .read_to_string(&mut input)
            .map_err(|error| CliError::file(format!("cannot read stdin: {error}")))?;
        input
    } else {
        fs::read_to_string(&args.request)
            .map_err(|error| CliError::file(format!("cannot read {}: {error}", args.request)))?
    };

    let request: DiffRequest = match serde_json::from_str(&input) {
        Ok(request) => request,
        Err(error) => {
            print_error_json(
                "INVALID_REQUEST",
                &error.to_string(),
                Some("The request must be valid JSON matching request-v1.schema.json."),
            );
            return Err(CliError {
                message: error.to_string(),
                hint: None,
                exit_code: 2,
            });
        }
    };

    match Engine::execute(request) {
        Ok(response) => {
            let rendered = render(&response, Format::Json, false).map_err(|error| {
                CliError::new(format!("failed to render JSON: {error:#}")).with_code(4)
            })?;
            write_stdout(&rendered)
        }
        Err(error) => {
            print_error_json(error.code(), &error.to_string(), error.hint());
            Err(CliError {
                message: error.to_string(),
                hint: None,
                exit_code: error.exit_code(),
            })
        }
    }
}

fn print_error_json(code: &str, message: &str, hint: Option<&str>) {
    let value = serde_json::json!({
        "error": {
            "code": code,
            "message": message,
            "hint": hint,
        }
    });
    let _ = write_stdout(&value.to_string());
}

fn run_version(args: VersionArgs) -> Result<(), CliError> {
    if args.json {
        let value = serde_json::json!({
            "name": "cdiff",
            "version": env!("CARGO_PKG_VERSION"),
            "schema_version": SCHEMA_VERSION,
            "engine": EngineInfo::current(),
        });
        write_stdout(&serde_json::to_string_pretty(&value).unwrap())
    } else {
        write_stdout(&format!(
            "cdiff {}\nschema {}",
            env!("CARGO_PKG_VERSION"),
            SCHEMA_VERSION
        ))
    }
}

fn write_stdout(text: &str) -> Result<(), CliError> {
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    stdout
        .write_all(text.as_bytes())
        .and_then(|_| stdout.write_all(b"\n"))
        .and_then(|_| stdout.flush())
        .map_err(|error| CliError::output(format!("cannot write to stdout: {error}")))
}

#[allow(dead_code)]
fn _unused_type_hint(_: &DiffResponse, _: &GitSpec) {}
