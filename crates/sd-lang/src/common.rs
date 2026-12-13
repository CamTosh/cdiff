use std::collections::HashMap;

use sd_core::hash::{hash_identity, hash_tokens, shingles};
use sd_core::model::SourceRange;
use sd_core::model::{Symbol, SymbolKind, Token};
use tree_sitter::Node;

pub struct TokenOptions {
    pub replace_identifiers: bool,
    pub skip_kinds: &'static [&'static str],
}

impl TokenOptions {
    pub const NONE: Self = Self {
        replace_identifiers: false,
        skip_kinds: &[],
    };

    pub const SIGNATURE: Self = Self {
        replace_identifiers: true,
        skip_kinds: &[],
    };
}

pub fn collect_tokens(node: Node<'_>, source: &str, options: &TokenOptions) -> Vec<Token> {
    let mut out = Vec::new();
    collect_into(node, source, options, None, &mut out);
    strip_trailing_commas(&mut out);
    out
}

pub fn collect_tokens_with_local_hook<F>(
    node: Node<'_>,
    source: &str,
    options: &TokenOptions,
    locals: &mut HashMap<String, String>,
    mut on_node: F,
) -> Vec<Token>
where
    F: FnMut(Node<'_>, &mut HashMap<String, String>),
{
    let mut out = Vec::new();
    collect_into_with_hook(node, source, options, locals, &mut on_node, &mut out);
    strip_trailing_commas(&mut out);
    out
}

pub fn insert_bindings(locals: &mut HashMap<String, String>, names: Vec<String>) {
    for name in names {
        let next = locals.len();
        locals.entry(name).or_insert_with(|| format!("$v{next}"));
    }
}

/// Compatibility wrapper for languages that still collect locals in a
/// separate pass. Prefer `collect_tokens_with_local_hook` for new code.
pub fn collect_tokens_with_locals(
    node: Node<'_>,
    source: &str,
    options: &TokenOptions,
    locals: &HashMap<String, String>,
) -> Vec<Token> {
    let mut locals = locals.clone();
    collect_tokens_with_local_hook(node, source, options, &mut locals, |_, _| {})
}

fn collect_into_with_hook<F>(
    node: Node<'_>,
    source: &str,
    options: &TokenOptions,
    locals: &mut HashMap<String, String>,
    on_node: &mut F,
    out: &mut Vec<Token>,
) where
    F: FnMut(Node<'_>, &mut HashMap<String, String>),
{
    on_node(node, locals);
    let kind = node.kind();
    if is_comment(kind) || options.skip_kinds.contains(&kind) {
        return;
    }

    if is_atomic(kind) {
        if let Some(text) = atomic_text(kind, node, source) {
            out.push(Token::new(kind, text, is_ident_kind(kind)));
        }
        return;
    }

    if node.child_count() == 0 {
        if let Ok(text) = node.utf8_text(source.as_bytes()) {
            let text = text.trim();
            if !text.is_empty() {
                let text = if options.replace_identifiers && kind == "identifier" {
                    "$param".to_string()
                } else if kind == "identifier" && !is_non_binding_identifier(node) {
                    locals
                        .get(text)
                        .cloned()
                        .unwrap_or_else(|| text.to_string())
                } else {
                    text.to_string()
                };
                out.push(Token::new(kind, text, is_ident_kind(kind)));
            }
        }
        return;
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_into_with_hook(child, source, options, locals, on_node, out);
    }
}

fn strip_trailing_commas(tokens: &mut Vec<Token>) {
    if tokens.len() < 2 {
        return;
    }
    let mut out = Vec::with_capacity(tokens.len());
    for (idx, token) in tokens.iter().enumerate() {
        if token.text.as_ref() == ","
            && tokens
                .get(idx + 1)
                .map(|next| matches!(next.text.as_ref(), ")" | "]" | "}"))
                .unwrap_or(false)
        {
            continue;
        }
        out.push(token.clone());
    }
    *tokens = out;
}

fn collect_into(
    node: Node<'_>,
    source: &str,
    options: &TokenOptions,
    locals: Option<&HashMap<String, String>>,
    out: &mut Vec<Token>,
) {
    let kind = node.kind();
    if is_comment(kind) || options.skip_kinds.contains(&kind) {
        return;
    }

    if is_atomic(kind) {
        if let Some(text) = atomic_text(kind, node, source) {
            out.push(Token::new(kind, text, is_ident_kind(kind)));
        }
        return;
    }

    if node.child_count() == 0 {
        if let Ok(text) = node.utf8_text(source.as_bytes()) {
            let text = text.trim();
            if !text.is_empty() {
                let text = if options.replace_identifiers && kind == "identifier" {
                    "$param".to_string()
                } else if let Some(locals) = locals {
                    if kind == "identifier" && !is_non_binding_identifier(node) {
                        locals
                            .get(text)
                            .cloned()
                            .unwrap_or_else(|| text.to_string())
                    } else {
                        text.to_string()
                    }
                } else {
                    text.to_string()
                };
                out.push(Token::new(kind, text, is_ident_kind(kind)));
            }
        }
        return;
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_into(child, source, options, locals, out);
    }
}

fn is_non_binding_identifier(node: Node<'_>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    if parent.kind() == "attribute" {
        if let Some(attribute) = parent.child_by_field_name("attribute") {
            if attribute.start_byte() == node.start_byte()
                && attribute.end_byte() == node.end_byte()
            {
                return true;
            }
        }
    }
    if parent.kind() == "keyword_argument" {
        if let Some(name) = parent.child_by_field_name("name") {
            if name.start_byte() == node.start_byte() && name.end_byte() == node.end_byte() {
                return true;
            }
        }
    }
    let mut ancestor = Some(parent);
    while let Some(current) = ancestor {
        if matches!(current.kind(), "type" | "return_type") {
            return true;
        }
        ancestor = current.parent();
    }
    false
}

pub fn node_text(node: Node<'_>, source: &str) -> String {
    node.utf8_text(source.as_bytes())
        .unwrap_or("")
        .trim()
        .to_string()
}

pub fn range(node: Node<'_>) -> SourceRange {
    let start = node.start_position();
    let end = node.end_position();
    SourceRange {
        start_line: (start.row + 1) as u32,
        start_column: (start.column + 1) as u32,
        end_line: (end.row + 1) as u32,
        end_column: (end.column + 1) as u32,
    }
}

pub struct SymbolParts {
    pub kind: SymbolKind,
    pub name: String,
    pub qualified_name: String,
    pub parent: Option<String>,
    pub file: String,
    pub range: SourceRange,
    pub signature_text: String,
    pub signature_tokens: Vec<Token>,
    pub body_tokens: Vec<Token>,
    pub is_public: bool,
}

pub fn make_symbol(parts: SymbolParts) -> Symbol {
    let signature_hash = hash_tokens(
        &format!("sig:{}", parts.kind.as_str()),
        &parts.signature_tokens,
    );
    let body_hash = hash_tokens(&format!("body:{}", parts.kind.as_str()), &parts.body_tokens);
    let identity_hash = hash_identity(
        parts.kind.as_str(),
        &parts.name,
        &signature_hash,
        &body_hash,
    );
    let shingles = shingles(&parts.body_tokens, 3);
    let id = format!(
        "sym_{}",
        short_hash(&format!(
            "{}:{}:{}",
            parts.file, parts.qualified_name, parts.range.start_line
        ))
    );
    Symbol {
        id,
        kind: parts.kind,
        name: parts.name,
        qualified_name: parts.qualified_name,
        parent: parts.parent,
        file: parts.file,
        range: parts.range,
        signature_text: parts.signature_text,
        signature_tokens: parts.signature_tokens,
        body_tokens: parts.body_tokens,
        signature_hash,
        body_hash,
        identity_hash,
        shingles,
        is_public: parts.is_public,
        parse_quality: sd_core::model::ParseQuality::Ok,
    }
}

pub fn short_hash(input: &str) -> String {
    let hash = blake3::hash(input.as_bytes());
    hash.to_hex()[..12].to_string()
}

pub fn field_text<'a>(node: Node<'_>, field: &str, source: &'a str) -> Option<&'a str> {
    node.child_by_field_name(field)
        .and_then(|n| n.utf8_text(source.as_bytes()).ok())
}

pub fn has_ancestor_kind(mut node: Node<'_>, kind: &str) -> bool {
    while let Some(parent) = node.parent() {
        if parent.kind() == kind {
            return true;
        }
        node = parent;
    }
    false
}

pub fn is_public_ts(node: Node<'_>, name: &str) -> bool {
    if name.starts_with('_') {
        return false;
    }
    if has_ancestor_kind(node, "export_statement") {
        return true;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if matches!(child.kind(), "export" | "export_statement") {
            return true;
        }
    }
    // A top-level TS function/class is module-local unless exported. Treat
    // it as public only when explicitly exported; this keeps `breaking`
    // conservative.
    false
}

pub fn is_public_python(_node: Node<'_>, name: &str) -> bool {
    !name.starts_with('_')
}

pub fn is_public_go(name: &str) -> bool {
    name.chars()
        .next()
        .map(|c| c.is_uppercase())
        .unwrap_or(false)
}

fn is_comment(kind: &str) -> bool {
    matches!(kind, "comment" | "line_comment" | "block_comment")
}

fn is_atomic(kind: &str) -> bool {
    matches!(
        kind,
        "string"
            | "template_string"
            | "regex"
            | "interpreted_string_literal"
            | "raw_string_literal"
            | "rune_literal"
            | "char_literal"
            | "jsx_text"
    )
}

fn atomic_text(kind: &str, node: Node<'_>, source: &str) -> Option<String> {
    let text = node.utf8_text(source.as_bytes()).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    Some(match kind {
        "string" | "interpreted_string_literal" | "char_literal" | "rune_literal" => {
            normalize_quoted(text)
        }
        _ => text.to_string(),
    })
}

fn normalize_quoted(text: &str) -> String {
    for quote in ["\"\"\"", "'''", "\"", "'", "`"] {
        if text.len() >= quote.len() * 2 && text.starts_with(quote) && text.ends_with(quote) {
            return text[quote.len()..text.len() - quote.len()].to_string();
        }
    }
    text.to_string()
}

fn is_ident_kind(kind: &str) -> bool {
    matches!(
        kind,
        "identifier"
            | "property_identifier"
            | "field_identifier"
            | "type_identifier"
            | "shorthand_property_identifier"
            | "shorthand_property_identifier_pattern"
            | "package_identifier"
            | "namespace_identifier"
            | "self"
            | "this"
            | "super"
            | "true"
            | "false"
            | "null"
            | "undefined"
            | "none"
            | "nil"
    )
}
