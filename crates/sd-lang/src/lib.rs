mod clike;
mod common;
mod go;
mod python;
mod typescript;

use sd_core::model::{FileUnit, Language};

pub fn parse(language: Language, path: &str, source: &str) -> FileUnit {
    match language {
        Language::TypeScript => typescript::parse(path, source, false),
        Language::JavaScript => typescript::parse_javascript(path, source),
        Language::Tsx => typescript::parse(path, source, true),
        Language::Python => python::parse(path, source),
        Language::Go => go::parse(path, source),
        Language::Rust
        | Language::Php
        | Language::C
        | Language::Cpp
        | Language::Zig
        | Language::Java
        | Language::CSharp
        | Language::Swift
        | Language::Ruby
        | Language::Bash => clike::parse(language, path, source),
    }
}
