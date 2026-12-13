use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use clap::{Args, Parser, Subcommand, ValueEnum};
use sd_core::model::Language;
use sd_core::schema::EngineInfo;
use sd_core::schema::{DiffRequest, DiffResponse, Options, RequestSource, SCHEMA_VERSION};
use sd_engine::{Engine, EngineError, GitSpec};
use sd_format::{render, Format};

const AFTER_HELP: &str = "\
Examples:
  cdiff                                  diff HEAD against the working tree
  cdiff --staged                         diff HEAD against the index
  cdiff HEAD~1                           diff HEAD~1 against the working tree
  cdiff main...HEAD                      diff the PR merge base against HEAD
  cdiff --base origin/main -- src/       diff a PR, restricted to src/
  cdiff --old a.ts --new b.ts            diff two files
  cdiff --format toon                    compact output for an agent
  cdiff --format text                    human-readable output
  cdiff --format json --pretty           pretty JSON";

#[derive(Parser, Debug)]
#[command(
    name = "cdiff",
    version,
    about = "Semantic code diff",
    long_about = "Semantic code diff for TypeScript/JavaScript/TSX, Python, Go, Rust, PHP, C, C++, Zig, Java, C#, Swift, Ruby and Bash.\n\nIt compares two revisions, or two files, and reports symbol-level changes (rename, move, modify, add, remove) instead of a line patch.",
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

    /// Language: typescript, javascript, tsx, python, go, rust, php, c, cpp, zig, java, csharp, swift, ruby, bash.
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
        Some(Command::Rpc(args)) => run_rpc(args),
        Some(Command::Version(args)) => run_version(args),
        None => run_diff(cli.diff),
    }
}

fn run_diff(args: DiffArgs) -> Result<(), CliError> {
    let options = build_options(&args);
    let request = build_request(&args, options)?;
    let response = Engine::execute(request).map_err(CliError::from_engine)?;
    let rendered = render(&response, args.format.into(), args.pretty)
        .map_err(|error| CliError::new(format!("failed to render output: {error:#}")))?;
    write_stdout(&rendered)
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

    Ok(DiffRequest {
        source: RequestSource::Git {
            repo,
            from,
            to,
            revspec,
            staged: args.staged,
            base: args.base.clone(),
            merge_base: args.merge_base,
            paths: args.paths.clone(),
        },
        options,
    })
}

fn build_options(args: &DiffArgs) -> Options {
    let mut options = Options::default();
    if let Some(min_confidence) = args.min_confidence {
        options.min_confidence = min_confidence.clamp(0.0, 1.0);
    }
    options.public_only = args.public_only;
    options
}

fn resolve_language(
    explicit: Option<&str>,
    old_path: Option<&Path>,
    new_path: Option<&Path>,
) -> Result<Language, CliError> {
    if let Some(explicit) = explicit {
        return Language::from_str(explicit).map_err(|_| {
            CliError::new(format!("unsupported language `{explicit}`")).with_hint(
                "Use typescript, javascript, tsx, python, go, rust, php, c, cpp, zig, java, csharp, swift, ruby or bash.",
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
            "Pass --language typescript|javascript|tsx|python|go|rust|php|c|cpp|zig|java|csharp|swift|ruby|bash.",
        ),
    )
}

fn read_text(path: &Path, max_bytes: usize) -> Result<String, CliError> {
    let metadata = fs::metadata(path).map_err(|error| {
        CliError::new(format!("cannot read {}: {error}", path.display()))
            .with_hint("Check the path and that the file is readable UTF-8.")
    })?;
    if metadata.len() as usize > max_bytes {
        return Err(CliError::new(format!(
            "{} is {} bytes, above the {} byte limit",
            path.display(),
            metadata.len(),
            max_bytes
        ))
        .with_hint("Raise max_file_bytes or diff a smaller file."));
    }
    fs::read_to_string(path).map_err(|error| {
        CliError::new(format!("cannot read {}: {error}", path.display()))
            .with_hint("Check the path and that the file is readable UTF-8.")
    })
}

fn run_rpc(args: RpcArgs) -> Result<(), CliError> {
    let input = if args.request == "-" {
        let mut input = String::new();
        io::stdin()
            .read_to_string(&mut input)
            .map_err(|error| CliError::new(format!("cannot read stdin: {error}")))?;
        input
    } else {
        fs::read_to_string(&args.request)
            .map_err(|error| CliError::new(format!("cannot read {}: {error}", args.request)))?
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
            let rendered = render(&response, Format::Json, false)
                .map_err(|error| CliError::new(format!("failed to render JSON: {error:#}")))?;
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
        .map_err(|error| CliError::new(format!("cannot write to stdout: {error}")))
}

#[allow(dead_code)]
fn _unused_type_hint(_: &DiffResponse, _: &GitSpec) {}
