use std::net::SocketAddr;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::DefaultBodyLimit;
use axum::extract::Query;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use clap::Parser;
use sd_core::schema::{
    Detail, DiffRequest, EngineInfo, ImpactMode, Options, RequestSource, SCHEMA_VERSION,
};
use sd_engine::{Engine, EngineError};
use sd_format::{render, render_refs, Format};
use serde::Deserialize;
use serde_json::json;
use tower_http::compression::CompressionLayer;

#[derive(Parser, Debug)]
#[command(name = "cdiff-api", about = "HTTP layer for cdiff", version)]
struct Args {
    /// Bind host.
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    /// Bind port.
    #[arg(long, default_value_t = 8787)]
    port: u16,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let app = Router::new()
        .route("/v1/health", get(health))
        .route("/v1/version", get(version))
        .route("/v1/diff", get(get_diff).post(post_diff))
        .route("/v1/refs", get(get_refs))
        .layer(DefaultBodyLimit::max(10 * 1024 * 1024))
        .layer(CompressionLayer::new());

    let addr: SocketAddr = format!("{}:{}", args.host, args.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    eprintln!("cdiff-api listening on http://{addr}");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({"status": "ok"}))
}

async fn version() -> Json<serde_json::Value> {
    Json(json!({
        "name": "cdiff",
        "version": env!("CARGO_PKG_VERSION"),
        "schema_version": SCHEMA_VERSION,
        "engine": EngineInfo::current(),
    }))
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct DiffQuery {
    repo: Option<String>,
    from: Option<String>,
    to: Option<String>,
    revspec: Option<String>,
    staged: Option<bool>,
    base: Option<String>,
    merge_base: Option<bool>,
    #[serde(rename = "path")]
    paths: Vec<String>,
    format: Option<String>,
    pretty: Option<bool>,
    min_confidence: Option<f64>,
    public_only: Option<bool>,
    /// Comma-separated symbol kinds, for example `kind=function,const`.
    kind: Option<String>,
    /// Comma-separated symbol kinds to drop, for example `exclude_kind=field`.
    exclude_kind: Option<String>,
    include_generated: Option<bool>,
    group_by: Option<String>,
    detail: Option<String>,
    snippets: Option<bool>,
    snippet_lines: Option<usize>,
    max_hunks: Option<usize>,
    impact: Option<String>,
    impact_sites: Option<usize>,
    offset: Option<usize>,
    limit: Option<usize>,
}

async fn get_diff(query: Result<Query<DiffQuery>, QueryRejection>) -> Result<Response, ApiError> {
    let Query(query) = query.map_err(|error| {
        ApiError(EngineError::invalid(
            error.body_text(),
            "Use query parameters such as repo, revspec, from, to, staged, base, path, format, min_confidence and public_only.",
        ))
    })?;
    let format = parse_format(query.format.as_deref())?;
    let mut options = Options::default();
    apply_query_options(&mut options, &query)?;
    let request = DiffRequest {
        source: RequestSource::Git {
            repo: query.repo.clone().unwrap_or_else(|| ".".to_string()),
            from: query.from.clone(),
            to: query.to.clone(),
            revspec: query.revspec.clone(),
            staged: query.staged.unwrap_or(false),
            base: query.base.clone(),
            merge_base: query.merge_base.unwrap_or(false),
            paths: query.paths.clone(),
        },
        options,
    };
    execute(request, format, query.pretty.unwrap_or(false)).await
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct RefsQuery {
    repo: Option<String>,
    symbol: Option<String>,
    container: Option<String>,
    format: Option<String>,
    pretty: Option<bool>,
    sites: Option<usize>,
}

async fn get_refs(query: Result<Query<RefsQuery>, QueryRejection>) -> Result<Response, ApiError> {
    let Query(query) = query.map_err(|error| {
        ApiError(EngineError::invalid(
            error.body_text(),
            "Use query parameters such as symbol, container, repo, format, pretty and sites.",
        ))
    })?;
    let symbol = query.symbol.clone().ok_or_else(|| {
        ApiError(EngineError::invalid(
            "missing required query parameter `symbol`",
            "Try GET /v1/refs?symbol=getUser&repo=.",
        ))
    })?;
    let symbol = match query
        .container
        .as_deref()
        .map(str::trim)
        .filter(|container| !container.is_empty())
    {
        Some(_) if symbol.contains('.') => {
            return Err(ApiError(EngineError::invalid(
                "--container cannot be combined with an already-qualified symbol",
                "Use either symbol=Type.member or symbol=member&container=Type.",
            )))
        }
        Some(container) => format!("{container}.{symbol}"),
        None => symbol,
    };
    let format = parse_format(query.format.as_deref())?;
    let repo = query.repo.clone();
    let sites = query.sites.unwrap_or(20);
    let response =
        tokio::task::spawn_blocking(move || Engine::refs(&symbol, repo.as_deref(), sites))
            .await
            .map_err(|error| {
                ApiError(EngineError::internal(format!(
                    "reference worker panicked: {error}"
                )))
            })?
            .map_err(ApiError)?;
    let body = render_refs(&response, format, query.pretty.unwrap_or(false)).map_err(|error| {
        ApiError(EngineError::internal(format!(
            "failed to render output: {error:#}"
        )))
    })?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, format.content_type())],
        body,
    )
        .into_response())
}

async fn post_diff(
    query: Result<Query<DiffQuery>, QueryRejection>,
    payload: Result<Json<DiffRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Query(query) = query.map_err(|error| {
        ApiError(EngineError::invalid(
            error.body_text(),
            "Use query parameters such as format, pretty, min_confidence and public_only.",
        ))
    })?;
    let format = parse_format(query.format.as_deref())?;
    let Json(mut request) = payload.map_err(|error| {
        ApiError(EngineError::invalid(
            error.body_text(),
            "Send a JSON body matching request-v1.schema.json.",
        ))
    })?;
    apply_query_options(&mut request.options, &query)?;
    execute(request, format, query.pretty.unwrap_or(false)).await
}

async fn execute(request: DiffRequest, format: Format, pretty: bool) -> Result<Response, ApiError> {
    let response = tokio::task::spawn_blocking(move || Engine::execute(request))
        .await
        .map_err(|error| {
            ApiError(EngineError::internal(format!(
                "diff worker panicked: {error}"
            )))
        })?
        .map_err(ApiError)?;
    let body = render(&response, format, pretty).map_err(|error| {
        ApiError(EngineError::internal(format!(
            "failed to render output: {error:#}"
        )))
    })?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, format.content_type())],
        body,
    )
        .into_response())
}

fn parse_format(value: Option<&str>) -> Result<Format, ApiError> {
    Format::parse(value.unwrap_or("json")).map_err(|message| {
        ApiError(EngineError::invalid(
            message,
            "Use format=json, format=toon or format=text.",
        ))
    })
}

fn apply_query_options(options: &mut Options, query: &DiffQuery) -> Result<(), ApiError> {
    if let Some(value) = query.min_confidence {
        options.min_confidence = value.clamp(0.0, 1.0);
    }
    if let Some(value) = query.public_only {
        options.public_only = value;
    }
    if let Some(value) = query.kind.as_deref() {
        options.kinds =
            sd_core::model::parse_symbol_kinds(&[value.to_string()]).map_err(|message| {
                ApiError(EngineError::invalid(
                    message,
                    "Use kind=function,const and exclude_kind=field,module.",
                ))
            })?;
    }
    if let Some(value) = query.exclude_kind.as_deref() {
        options.exclude_kinds =
            sd_core::model::parse_symbol_kinds(&[value.to_string()]).map_err(|message| {
                ApiError(EngineError::invalid(
                    message,
                    "Use kind=function,const and exclude_kind=field,module.",
                ))
            })?;
    }
    if let Some(value) = query.include_generated {
        options.include_generated = value;
    }
    if let Some(value) = query.group_by.as_deref() {
        options.group_by = match value {
            "file" => sd_core::schema::GroupBy::File,
            "role" => sd_core::schema::GroupBy::Role,
            "kind" => sd_core::schema::GroupBy::Kind,
            other => {
                return Err(ApiError(EngineError::invalid(
                    format!("invalid group_by `{other}`"),
                    "Use group_by=file, group_by=role or group_by=kind.",
                )))
            }
        };
    }
    if let Some(value) = query.detail.as_deref() {
        options.detail = match value {
            "manifest" => Detail::Manifest,
            "summary" => Detail::Summary,
            "digest" => Detail::Digest,
            "full" => Detail::Full,
            other => {
                return Err(ApiError(EngineError::invalid(
                    format!("invalid detail `{other}`"),
                    "Use detail=manifest, detail=summary, detail=digest or detail=full.",
                )))
            }
        };
    }
    if let Some(value) = query.snippets {
        options.snippets = value;
    }
    if let Some(value) = query.snippet_lines {
        options.snippet_lines = value;
    }
    if let Some(value) = query.max_hunks {
        options.max_hunks = value;
    }
    if let Some(value) = query.impact.as_deref() {
        options.impact = match value {
            "off" => ImpactMode::Off,
            "changed" => ImpactMode::Changed,
            "indexed" | "index" => ImpactMode::Indexed,
            "repo" => ImpactMode::Repo,
            other => {
                return Err(ApiError(EngineError::invalid(
                    format!("invalid impact `{other}`"),
                    "Use impact=off, impact=changed, impact=indexed or impact=repo.",
                )))
            }
        };
    }
    if let Some(value) = query.impact_sites {
        options.impact_sites = value;
    }
    if let Some(value) = query.offset {
        options.offset = value;
    }
    if let Some(value) = query.limit {
        options.limit = value;
    }
    Ok(())
}

struct ApiError(EngineError);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.0.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let body = json!({
            "error": {
                "code": self.0.code(),
                "message": self.0.to_string(),
                "hint": self.0.hint(),
            }
        });
        (status, Json(body)).into_response()
    }
}
