use std::io::{self, BufRead, Write};
use std::str::FromStr;

use anyhow::{Context, Result};
use sd_core::model::Language;
use sd_core::schema::{Detail, DiffRequest, ImpactMode, Options, RequestSource};
use sd_engine::{Engine, EngineError};
use sd_format::{render, render_refs, Format};
use serde_json::{json, Value};

const PROTOCOL_VERSION: &str = "2024-11-05";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help();
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("cdiff-mcp {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if !args.is_empty() {
        eprintln!("cdiff-mcp: unexpected arguments: {}", args.join(" "));
        eprintln!("hint: run `cdiff-mcp --help`.");
        std::process::exit(2);
    }

    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.context("failed to read stdin")?;
        if line.trim().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(error) => {
                write_message(
                    &mut stdout,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": null,
                        "error": {"code": -32700, "message": format!("parse error: {error}")}
                    }),
                )?;
                continue;
            }
        };
        if let Some(response) = handle(message) {
            write_message(&mut stdout, &response)?;
        }
    }
    Ok(())
}

fn print_help() {
    println!(
        "cdiff-mcp {}\n\nMCP stdio server for cdiff.\n\nTools:\n  diff_worktree  HEAD vs working tree (or index with staged=true)\n  diff_range     any two git revisions, optional merge_base\n  diff_manifest  cheap file manifest, no parsing (--stat)\n  diff_files     two source strings\n\nTool output defaults to TOON; pass format=json for the full contract.\n\nRun without arguments to start the stdio server.",
        env!("CARGO_PKG_VERSION")
    );
}

fn write_message(stdout: &mut impl Write, message: &Value) -> Result<()> {
    serde_json::to_writer(&mut *stdout, message)?;
    stdout.write_all(b"\n")?;
    stdout.flush()?;
    Ok(())
}

fn handle(message: Value) -> Option<Value> {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(|value| value.as_str());
    let params = message.get("params").cloned().unwrap_or(Value::Null);

    if method.is_none() {
        return id.map(|id| error_response(id, -32600, "invalid request"));
    }

    let method = method.unwrap();
    let Some(id) = id else {
        // Notifications (including notifications/initialized) never get a response.
        return None;
    };

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "cdiff", "version": env!("CARGO_PKG_VERSION")},
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => call_tool(&params),
        _ => return Some(error_response(id, -32601, "method not found")),
    };

    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(error) => error_response(id, -32602, &error),
    })
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message}
    })
}

fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "diff_worktree",
            "description": "Semantic changes between HEAD and the working tree, or between HEAD and the index with staged=true. Returns TOON by default.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "repo": {"type": "string", "description": "Repository path (default .)."},
                    "paths": {"type": "array", "items": {"type": "string"}, "description": "Optional path filters."},
                    "staged": {"type": "boolean", "default": false},
                    "format": {"type": "string", "enum": ["toon", "json", "text"], "default": "toon"},
                    "min_confidence": {"type": "number", "minimum": 0, "maximum": 1},
                    "public_only": {"type": "boolean", "default": false, "description": "Only include public symbols."},
                    "kind": {"type": "array", "items": {"type": "string"}, "description": "Only these symbol kinds (function, method, class, interface, type, struct, enum, const, var, module, field, macro)."},
                    "exclude_kind": {"type": "array", "items": {"type": "string"}, "description": "Drop these symbol kinds."},
                    "include_generated": {"type": "boolean", "default": false, "description": "Analyze generated files (lockfiles, build output) instead of skipping and reporting them."},
                    "group_by": {"type": "string", "enum": ["file", "role", "kind"], "default": "file", "description": "Primary grouping for digest aggregates."},
                    "detail": {"type": "string", "enum": ["manifest", "summary", "digest", "full"], "default": "full", "description": "manifest is cheap and parse-free; summary omits snippets and impact sites; digest returns whole-set aggregates with no change rows."},
                    "snippets": {"type": "boolean", "default": true, "description": "Attach changed-line snippets."},
                    "snippet_lines": {"type": "integer", "minimum": 0, "default": 4},
                    "max_hunks": {"type": "integer", "minimum": 0, "default": 8},
                    "impact": {"type": "string", "enum": ["off", "changed", "indexed", "repo"], "default": "indexed", "description": "Reference check scope. indexed (default) classifies code vs comment/string/doc references; repo is a plain textual scan."},
                    "impact_sites": {"type": "integer", "minimum": 0, "default": 3},
                    "offset": {"type": "integer", "minimum": 0, "default": 0},
                    "limit": {"type": "integer", "minimum": 0, "default": 100, "description": "Page size; 0 means unlimited."},
                }
            }
        }),
        json!({
            "name": "diff_range",
            "description": "Semantic changes between two git revisions. Use merge_base=true for PR-style comparison. Returns TOON by default.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "repo": {"type": "string", "description": "Repository path (default .)."},
                    "from": {"type": "string", "description": "Old revision."},
                    "to": {"type": "string", "description": "New revision, WORKTREE or INDEX."},
                    "merge_base": {"type": "boolean", "default": false},
                    "paths": {"type": "array", "items": {"type": "string"}},
                    "format": {"type": "string", "enum": ["toon", "json", "text"], "default": "toon"},
                    "min_confidence": {"type": "number", "minimum": 0, "maximum": 1},
                    "public_only": {"type": "boolean", "default": false, "description": "Only include public symbols."},
                    "kind": {"type": "array", "items": {"type": "string"}, "description": "Only these symbol kinds (function, method, class, interface, type, struct, enum, const, var, module, field, macro)."},
                    "exclude_kind": {"type": "array", "items": {"type": "string"}, "description": "Drop these symbol kinds."},
                    "include_generated": {"type": "boolean", "default": false, "description": "Analyze generated files (lockfiles, build output) instead of skipping and reporting them."},
                    "group_by": {"type": "string", "enum": ["file", "role", "kind"], "default": "file", "description": "Primary grouping for digest aggregates."},
                    "detail": {"type": "string", "enum": ["manifest", "summary", "digest", "full"], "default": "full", "description": "manifest is cheap and parse-free; summary omits snippets and impact sites; digest returns whole-set aggregates with no change rows."},
                    "snippets": {"type": "boolean", "default": true, "description": "Attach changed-line snippets."},
                    "snippet_lines": {"type": "integer", "minimum": 0, "default": 4},
                    "max_hunks": {"type": "integer", "minimum": 0, "default": 8},
                    "impact": {"type": "string", "enum": ["off", "changed", "indexed", "repo"], "default": "indexed", "description": "Reference check scope. indexed (default) classifies code vs comment/string/doc references; repo is a plain textual scan."},
                    "impact_sites": {"type": "integer", "minimum": 0, "default": 3},
                    "offset": {"type": "integer", "minimum": 0, "default": 0},
                    "limit": {"type": "integer", "minimum": 0, "default": 100, "description": "Page size; 0 means unlimited."},
                },
                "required": ["from", "to"]
            }
        }),
        json!({
            "name": "diff_manifest",
            "description": "Cheap manifest of changed files with insertion/deletion counts. Does not parse, so it never makes semantic claims. Use it to decide what to diff next.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "repo": {"type": "string", "description": "Repository path (default .)."},
                    "from": {"type": "string", "description": "Old revision (default HEAD)."},
                    "to": {"type": "string", "description": "New revision, WORKTREE or INDEX (default WORKTREE)."},
                    "merge_base": {"type": "boolean", "default": false},
                    "paths": {"type": "array", "items": {"type": "string"}},
                    "format": {"type": "string", "enum": ["toon", "json", "text"], "default": "toon"}
                }
            }
        }),
        json!({
            "name": "references",
            "description": "Find references to a symbol in the working tree before editing it. Uses the same one-shot lexical index as indexed impact: sites are classified code, comment, string or doc. Returns TOON by default.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "symbol": {"type": "string", "description": "Symbol to look up, for example getUser or User.fetch."},
                    "container": {"type": "string", "description": "Qualify an unqualified symbol, for example container=Store for symbol=cookie."},
                    "repo": {"type": "string", "description": "Repository path (default .)."},
                    "format": {"type": "string", "enum": ["toon", "json", "text"], "default": "toon"},
                    "sites": {"type": "integer", "minimum": 0, "default": 20, "description": "Maximum reported sites; 0 means unlimited."}
                },
                "required": ["symbol"]
            }
        }),
        json!({
            "name": "diff_files",
            "description": "Semantic changes between two source strings. Returns TOON by default.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "language": {"type": "string", "enum": ["typescript", "javascript", "tsx", "python", "go", "rust", "php", "c", "cpp", "zig", "java", "csharp", "swift", "ruby", "bash", "json", "yaml", "toml", "sql", "markdown"]},
                    "old": {"type": "string"},
                    "new": {"type": "string"},
                    "old_path": {"type": "string", "description": "Path of the old side used in locations, for example `src/api.ts`."},
                    "new_path": {"type": "string", "description": "Path of the new side. Defaults to old_path."},
                    "path": {"type": "string", "description": "Deprecated alias for old_path."},
                    "format": {"type": "string", "enum": ["toon", "json", "text"], "default": "toon"},
                    "min_confidence": {"type": "number", "minimum": 0, "maximum": 1},
                    "public_only": {"type": "boolean", "default": false, "description": "Only include public symbols."},
                    "kind": {"type": "array", "items": {"type": "string"}, "description": "Only these symbol kinds (function, method, class, interface, type, struct, enum, const, var, module, field, macro)."},
                    "exclude_kind": {"type": "array", "items": {"type": "string"}, "description": "Drop these symbol kinds."},
                    "include_generated": {"type": "boolean", "default": false, "description": "Analyze generated files (lockfiles, build output) instead of skipping and reporting them."},
                    "group_by": {"type": "string", "enum": ["file", "role", "kind"], "default": "file", "description": "Primary grouping for digest aggregates."},
                    "detail": {"type": "string", "enum": ["manifest", "summary", "digest", "full"], "default": "full", "description": "manifest is cheap and parse-free; summary omits snippets and impact sites; digest returns whole-set aggregates with no change rows."},
                    "snippets": {"type": "boolean", "default": true, "description": "Attach changed-line snippets."},
                    "snippet_lines": {"type": "integer", "minimum": 0, "default": 4},
                    "max_hunks": {"type": "integer", "minimum": 0, "default": 8},
                    "impact": {"type": "string", "enum": ["off", "changed", "indexed", "repo"], "default": "indexed", "description": "Reference check scope. indexed (default) classifies code vs comment/string/doc references; repo is a plain textual scan."},
                    "impact_sites": {"type": "integer", "minimum": 0, "default": 3},
                    "offset": {"type": "integer", "minimum": 0, "default": 0},
                    "limit": {"type": "integer", "minimum": 0, "default": 100, "description": "Page size; 0 means unlimited."},
                },
                "required": ["language", "old", "new"]
            }
        }),
    ]
}

fn call_tool(params: &Value) -> Result<Value, String> {
    let name = params
        .get("name")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "tools/call requires a tool name".to_string())?;
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    if name == "references" {
        return call_references(&arguments);
    }

    let (request, format) = build_request(name, &arguments).map_err(|error| {
        format!(
            "{}: {}{}",
            error.code(),
            error,
            error
                .hint()
                .map(|hint| format!("\nhint: {hint}"))
                .unwrap_or_default()
        )
    })?;

    match Engine::execute(request) {
        Ok(response) => {
            let text = render(&response, format, false)
                .map_err(|error| format!("failed to render output: {error:#}"))?;
            Ok(json!({
                "content": [{"type": "text", "text": text}],
                "isError": false
            }))
        }
        Err(error) => Ok(json!({
            "content": [{
                "type": "text",
                "text": format!(
                    "{}: {}{}",
                    error.code(),
                    error,
                    error.hint().map(|hint| format!("\nhint: {hint}")).unwrap_or_default()
                )
            }],
            "isError": true
        })),
    }
}

fn call_references(arguments: &Value) -> Result<Value, String> {
    let mut symbol = required_string(arguments, "symbol").map_err(tool_error)?;
    if let Some(container) = arguments
        .get("container")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|container| !container.is_empty())
    {
        if symbol.contains('.') {
            return Err(
                "container cannot be combined with an already-qualified symbol".to_string(),
            );
        }
        symbol = format!("{container}.{symbol}");
    }
    let repo = arguments.get("repo").and_then(|value| value.as_str());
    let sites = arguments
        .get("sites")
        .and_then(|value| value.as_u64())
        .map(|value| value as usize)
        .unwrap_or(20);
    let format = Format::parse(
        arguments
            .get("format")
            .and_then(|value| value.as_str())
            .unwrap_or("toon"),
    )
    .map_err(|message| message.to_string())?;
    match Engine::refs(&symbol, repo, sites) {
        Ok(response) => {
            let text = render_refs(&response, format, false)
                .map_err(|error| format!("failed to render output: {error:#}"))?;
            Ok(json!({
                "content": [{"type": "text", "text": text}],
                "isError": false
            }))
        }
        Err(error) => Ok(json!({
            "content": [{"type": "text", "text": tool_error(error)}],
            "isError": true
        })),
    }
}

fn tool_error(error: EngineError) -> String {
    format!(
        "{}: {}{}",
        error.code(),
        error,
        error
            .hint()
            .map(|hint| format!("\nhint: {hint}"))
            .unwrap_or_default()
    )
}

fn build_request(name: &str, arguments: &Value) -> Result<(DiffRequest, Format), EngineError> {
    let format = Format::parse(
        arguments
            .get("format")
            .and_then(|value| value.as_str())
            .unwrap_or("toon"),
    )
    .map_err(|message| {
        EngineError::invalid(message, "Use format=toon, format=json or format=text.")
    })?;
    let mut options = Options::default();
    if let Some(value) = arguments
        .get("min_confidence")
        .and_then(|value| value.as_f64())
    {
        options.min_confidence = value.clamp(0.0, 1.0);
    }
    options.public_only = arguments
        .get("public_only")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    options.kinds = sd_core::model::parse_symbol_kinds(&string_array(arguments.get("kind")))
        .map_err(|message| {
            EngineError::invalid(
                message,
                "Use kind=[\"function\", \"const\"] and exclude_kind=[\"field\"].",
            )
        })?;
    options.exclude_kinds = sd_core::model::parse_symbol_kinds(&string_array(
        arguments.get("exclude_kind"),
    ))
    .map_err(|message| {
        EngineError::invalid(
            message,
            "Use kind=[\"function\", \"const\"] and exclude_kind=[\"field\"].",
        )
    })?;
    options.include_generated = arguments
        .get("include_generated")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    if let Some(value) = arguments.get("group_by").and_then(|value| value.as_str()) {
        options.group_by = match value {
            "file" => sd_core::schema::GroupBy::File,
            "role" => sd_core::schema::GroupBy::Role,
            "kind" => sd_core::schema::GroupBy::Kind,
            other => {
                return Err(EngineError::invalid(
                    format!("invalid group_by `{other}`"),
                    "Use group_by=file, group_by=role or group_by=kind.",
                ))
            }
        };
    }
    if let Some(value) = arguments.get("detail").and_then(|value| value.as_str()) {
        options.detail = match value {
            "manifest" => Detail::Manifest,
            "summary" => Detail::Summary,
            "digest" => Detail::Digest,
            "full" => Detail::Full,
            other => {
                return Err(EngineError::invalid(
                    format!("invalid detail `{other}`"),
                    "Use detail=manifest, detail=summary, detail=digest or detail=full.",
                ))
            }
        };
    }
    if let Some(value) = arguments.get("snippets").and_then(|value| value.as_bool()) {
        options.snippets = value;
    }
    if let Some(value) = arguments
        .get("snippet_lines")
        .and_then(|value| value.as_u64())
    {
        options.snippet_lines = value as usize;
    }
    if let Some(value) = arguments.get("max_hunks").and_then(|value| value.as_u64()) {
        options.max_hunks = value as usize;
    }
    if let Some(value) = arguments.get("impact").and_then(|value| value.as_str()) {
        options.impact = match value {
            "off" => ImpactMode::Off,
            "changed" => ImpactMode::Changed,
            "indexed" | "index" => ImpactMode::Indexed,
            "repo" => ImpactMode::Repo,
            other => {
                return Err(EngineError::invalid(
                    format!("invalid impact `{other}`"),
                    "Use impact=off, impact=changed, impact=indexed or impact=repo.",
                ))
            }
        };
    }
    if let Some(value) = arguments
        .get("impact_sites")
        .and_then(|value| value.as_u64())
    {
        options.impact_sites = value as usize;
    }
    if let Some(value) = arguments.get("offset").and_then(|value| value.as_u64()) {
        options.offset = value as usize;
    }
    if let Some(value) = arguments.get("limit").and_then(|value| value.as_u64()) {
        options.limit = value as usize;
    }
    let repo = arguments
        .get("repo")
        .and_then(|value| value.as_str())
        .unwrap_or(".")
        .to_string();
    let paths = string_array(arguments.get("paths"));

    if name == "diff_manifest" {
        options.detail = Detail::Manifest;
    }
    let source = match name {
        "diff_manifest" => RequestSource::Git {
            repo,
            from: Some(
                arguments
                    .get("from")
                    .and_then(|value| value.as_str())
                    .unwrap_or("HEAD")
                    .to_string(),
            ),
            to: Some(
                arguments
                    .get("to")
                    .and_then(|value| value.as_str())
                    .unwrap_or("WORKTREE")
                    .to_string(),
            ),
            revspec: None,
            staged: false,
            base: None,
            merge_base: arguments
                .get("merge_base")
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
            paths,
        },
        "diff_worktree" => RequestSource::Git {
            repo,
            from: Some("HEAD".to_string()),
            to: Some(
                if arguments
                    .get("staged")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false)
                {
                    "INDEX"
                } else {
                    "WORKTREE"
                }
                .to_string(),
            ),
            revspec: None,
            staged: false,
            base: None,
            merge_base: false,
            paths,
        },
        "diff_range" => RequestSource::Git {
            repo,
            from: Some(required_string(arguments, "from")?),
            to: Some(required_string(arguments, "to")?),
            revspec: None,
            staged: false,
            base: None,
            merge_base: arguments
                .get("merge_base")
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
            paths,
        },
        "diff_files" => {
            let language =
                Language::from_str(&required_string(arguments, "language")?).map_err(|_| {
                    EngineError::invalid(
                        "unsupported language",
                        "Use typescript, javascript, tsx, python, go, rust, php, c, cpp, zig, java, csharp, swift, ruby, bash, json, yaml, toml, sql or markdown.",
                    )
                })?;
            RequestSource::Inline {
                language,
                old: required_string(arguments, "old")?,
                new: required_string(arguments, "new")?,
                old_path: arguments
                    .get("old_path")
                    .or_else(|| arguments.get("path"))
                    .and_then(|value| value.as_str())
                    .map(str::to_string),
                new_path: arguments
                    .get("new_path")
                    .and_then(|value| value.as_str())
                    .map(str::to_string),
            }
        }
        other => {
            return Err(EngineError::invalid(
                format!("unknown tool `{other}`"),
                "Call tools/list to see available tools.",
            ))
        }
    };

    Ok((DiffRequest { source, options }, format))
}

fn required_string(arguments: &Value, field: &str) -> Result<String, EngineError> {
    arguments
        .get(field)
        .and_then(|value| value.as_str())
        .map(str::to_string)
        .ok_or_else(|| {
            EngineError::invalid(
                format!("missing required argument `{field}`"),
                "Check the tool input schema.",
            )
        })
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}
