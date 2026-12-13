use sd_core::model::Language;
use sd_core::schema::{DiffResponse, EffectiveMode, Stats};
use sd_format::{render, Format};

fn empty_response() -> DiffResponse {
    DiffResponse::new(
        Language::TypeScript,
        EffectiveMode::Fast,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Stats::default(),
        Vec::new(),
    )
}

#[test]
fn json_includes_risk_and_counts() {
    let json = render(&empty_response(), Format::Json, false).unwrap();
    assert!(json.contains("\"risk\""), "{json}");
    assert!(json.contains("\"counts\""), "{json}");
    assert!(json.contains("\"level\":\"low\""), "{json}");
}

#[test]
fn toon_includes_risk_and_counts() {
    let toon = render(&empty_response(), Format::Toon, false).unwrap();
    assert!(toon.contains("risk: low"), "{toon}");
    assert!(toon.contains("counts: add=0"), "{toon}");
}

#[test]
fn text_includes_risk_and_counts() {
    let text = render(&empty_response(), Format::Text, false).unwrap();
    assert!(text.contains("risk low"), "{text}");
    assert!(text.contains("counts add=0"), "{text}");
}
