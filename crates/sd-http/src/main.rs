use std::net::SocketAddr;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::DefaultBodyLimit;
use axum::extract::Query;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use clap::Parser;
use sd_core::schema::{DiffRequest, EngineInfo, Options, RequestSource, SCHEMA_VERSION};
use sd_engine::{Engine, EngineError};
use sd_format::{render, Format};
use serde::Deserialize;
use serde_json::json;
use tower_http::compression::CompressionLayer;

#[derive(Parser, Debug)]
#[command(name = "cdiff-api", about = "HTTP layer for cdiff")]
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
}

async fn get_diff(query: Result<Query<DiffQuery>, QueryRejection>) -> Result<Response, ApiError> {
    let Query(query) = query.map_err(|error| {
        ApiError(EngineError::invalid(
            error.body_text(),
            "Use query parameters such as repo, revspec, from, to, staged, base, path, format, min_confidence and public_only.",
        ))
    })?;
    let format = parse_format(query.format.as_deref())?;
    let request = DiffRequest {
        source: RequestSource::Git {
            repo: query.repo.unwrap_or_else(|| ".".to_string()),
            from: query.from,
            to: query.to,
            revspec: query.revspec,
            staged: query.staged.unwrap_or(false),
            base: query.base,
            merge_base: query.merge_base.unwrap_or(false),
            paths: query.paths,
        },
        options: options(query.min_confidence, query.public_only),
    };
    execute(request, format, query.pretty.unwrap_or(false)).await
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
    if let Some(min_confidence) = query.min_confidence {
        request.options.min_confidence = min_confidence.clamp(0.0, 1.0);
    }
    if let Some(public_only) = query.public_only {
        request.options.public_only = public_only;
    }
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

fn options(min_confidence: Option<f64>, public_only: Option<bool>) -> Options {
    let mut options = Options::default();
    if let Some(value) = min_confidence {
        options.min_confidence = value.clamp(0.0, 1.0);
    }
    if let Some(value) = public_only {
        options.public_only = value;
    }
    options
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
