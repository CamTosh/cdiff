use std::io::{self, BufRead, Write};
use std::str::FromStr;

use anyhow::{Context, Result};
use sd_core::model::Language;
use sd_core::schema::{DiffRequest, Options, RequestSource};
use sd_engine::{Engine, EngineError};
use sd_format::{render, Format};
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
        "cdiff-mcp {}\n\nMCP stdio server for cdiff.\n\nTools:\n  diff_worktree  HEAD vs working tree (or index with staged=true)\n  diff_range     any two git revisions, optional merge_base\n  diff_files     two source strings\n\nTool output defaults to TOON; pass format=json for the full contract.\n\nRun without arguments to start the stdio server.",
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
                    "public_only": {"type": "boolean", "default": false, "description": "Only include public symbols."}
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
                    "public_only": {"type": "boolean", "default": false, "description": "Only include public symbols."}
                },
                "required": ["from", "to"]
            }
        }),
        json!({
            "name": "diff_files",
            "description": "Semantic changes between two source strings. Returns TOON by default.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "language": {"type": "string", "enum": ["typescript", "javascript", "tsx", "python", "go", "rust", "php", "c", "cpp", "zig", "java", "csharp", "swift", "ruby", "bash"]},
                    "old": {"type": "string"},
                    "new": {"type": "string"},
                    "old_path": {"type": "string", "description": "Path of the old side used in locations, for example `src/api.ts`."},
                    "new_path": {"type": "string", "description": "Path of the new side. Defaults to old_path."},
                    "path": {"type": "string", "description": "Deprecated alias for old_path."},
                    "format": {"type": "string", "enum": ["toon", "json", "text"], "default": "toon"},
                    "min_confidence": {"type": "number", "minimum": 0, "maximum": 1},
                    "public_only": {"type": "boolean", "default": false, "description": "Only include public symbols."}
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
    let repo = arguments
        .get("repo")
        .and_then(|value| value.as_str())
        .unwrap_or(".")
        .to_string();
    let paths = string_array(arguments.get("paths"));

    let source = match name {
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
                        "Use typescript, javascript, tsx, python, go, rust, php, c, cpp, zig, java, csharp, swift, ruby or bash.",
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
