mod common;
mod go;
mod python;
mod typescript;

use sd_core::model::{FileUnit, Language};

pub fn parse(language: Language, path: &str, source: &str) -> FileUnit {
    match language {
        Language::TypeScript => typescript::parse(path, source, false),
        Language::Tsx => typescript::parse(path, source, true),
        Language::Python => python::parse(path, source),
        Language::Go => go::parse(path, source),
    }
}
