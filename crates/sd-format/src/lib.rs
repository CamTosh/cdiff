mod refs;
mod text;
mod toon;

use anyhow::Result;
use sd_core::schema::{DiffResponse, RefsResponse};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Json,
    Toon,
    Text,
}

impl Format {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.to_ascii_lowercase().as_str() {
            "json" => Ok(Self::Json),
            "toon" | "agent" => Ok(Self::Toon),
            "text" | "human" => Ok(Self::Text),
            other => Err(format!(
                "unsupported format `{other}` (expected json, toon or text)"
            )),
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Json => "application/json; charset=utf-8",
            Self::Toon => "text/toon; charset=utf-8",
            Self::Text => "text/plain; charset=utf-8",
        }
    }
}

pub fn render(response: &DiffResponse, format: Format, pretty: bool) -> Result<String> {
    match format {
        Format::Json => {
            if pretty {
                Ok(serde_json::to_string_pretty(response)?)
            } else {
                Ok(serde_json::to_string(response)?)
            }
        }
        Format::Toon => toon::render(response),
        Format::Text => Ok(text::render(response)),
    }
}

/// Render a pre-edit reference lookup (`cdiff refs <symbol>`).
///
/// This is a separate payload from a diff, so it has its own compact JSON/TOON
/// shape rather than being forced into `DiffResponse`.
pub fn render_refs(response: &RefsResponse, format: Format, pretty: bool) -> Result<String> {
    match format {
        Format::Json => {
            if pretty {
                Ok(serde_json::to_string_pretty(response)?)
            } else {
                Ok(serde_json::to_string(response)?)
            }
        }
        Format::Toon => refs::render_toon(response),
        Format::Text => Ok(refs::render_text(response)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sd_core::model::Language;
    use sd_core::schema::{DiffResponse, EffectiveMode, Stats};

    #[test]
    fn parses_agent_alias() {
        assert_eq!(Format::parse("agent").unwrap(), Format::Toon);
        assert_eq!(Format::parse("json").unwrap(), Format::Json);
        assert!(Format::parse("yaml").is_err());
    }

    #[test]
    fn renders_all_formats() {
        let response = DiffResponse::new(
            Language::TypeScript,
            EffectiveMode::Fast,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Stats::default(),
            Vec::new(),
        );
        let json = render(&response, Format::Json, false).unwrap();
        assert!(json.contains("schema_version"));
        let toon = render(&response, Format::Toon, false).unwrap();
        assert!(toon.contains("changes: []"));
        let text = render(&response, Format::Text, false).unwrap();
        assert!(text.contains("No changed files"));
    }
}
