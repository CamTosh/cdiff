use std::collections::HashMap;

use rayon::prelude::*;
use sd_core::model::{FileUnit, Language, ParseQuality, Symbol, SymbolKind, Token};
use tree_sitter::{Node, Parser};

use crate::common::{
    collect_tokens, collect_tokens_with_local_hook, field_text, insert_bindings, is_public_ts,
    make_symbol, node_text, range, SymbolParts, TokenOptions,
};

const CLASS_BODY_SKIP: &[&str] = &[
    "method_definition",
    "abstract_method_signature",
    "method_signature",
    "class_declaration",
    "class",
    "public_field_definition",
    "property_signature",
    "field_definition",
];

pub fn parse(path: &str, source: &str, tsx: bool) -> FileUnit {
    let (language, grammar) = if tsx {
        (Language::Tsx, tree_sitter_typescript::LANGUAGE_TSX.into())
    } else {
        (
            Language::TypeScript,
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        )
    };
    parse_with_language(path, source, grammar, language)
}

pub fn parse_javascript(path: &str, source: &str) -> FileUnit {
    parse_with_language(
        path,
        source,
        tree_sitter_javascript::LANGUAGE.into(),
        Language::JavaScript,
    )
}

fn parse_with_language(
    path: &str,
    source: &str,
    grammar: tree_sitter::Language,
    language: Language,
) -> FileUnit {
    let mut parser = Parser::new();
    parser
        .set_language(&grammar)
        .expect("failed to load JavaScript/TypeScript grammar");
    let tree = parser
        .parse(source, None)
        .expect("tree-sitter returned no tree");
    let root = tree.root_node();
    let mut cursor = root.walk();
    let top_level: Vec<Node<'_>> = root.children(&mut cursor).collect();
    let mut symbols = if top_level.len() >= 16 {
        top_level
            .par_iter()
            .map(|child| {
                let mut out = Vec::new();
                walk_top_level(*child, source, path, None, false, &mut out);
                out
            })
            .collect::<Vec<Vec<Symbol>>>()
            .into_iter()
            .flatten()
            .collect()
    } else {
        let mut out = Vec::new();
        for child in top_level {
            walk_top_level(child, source, path, None, false, &mut out);
        }
        out
    };

    let parse_quality = if root.has_error() {
        ParseQuality::Degraded
    } else {
        ParseQuality::Ok
    };
    if parse_quality == ParseQuality::Degraded {
        for symbol in &mut symbols {
            symbol.parse_quality = ParseQuality::Degraded;
        }
    }
    FileUnit::new(path, language, source, symbols, parse_quality, Vec::new())
}

fn walk_top_level(
    node: Node<'_>,
    source: &str,
    file: &str,
    parent: Option<&str>,
    exported: bool,
    out: &mut Vec<Symbol>,
) {
    match node.kind() {
        "export_statement" => {
            if let Some(decl) = node.child_by_field_name("declaration") {
                walk_top_level(decl, source, file, parent, true, out);
            }
        }
        "function_declaration" | "generator_function_declaration" => {
            if let Some(symbol) = extract_function(node, source, file, parent, exported) {
                out.push(symbol);
            }
        }
        "class_declaration" | "abstract_class_declaration" => {
            extract_class(node, source, file, parent, exported, out);
        }
        "interface_declaration" => {
            if let Some(symbol) = extract_interface(node, source, file, parent, exported) {
                let qualified_name = symbol.qualified_name.clone();
                out.push(symbol);
                extract_type_fields(node, source, file, &qualified_name, exported, out);
            }
        }
        "type_alias_declaration" => {
            if let Some(symbol) = extract_type_alias(node, source, file, parent, exported) {
                out.push(symbol);
            }
        }
        "enum_declaration" => {
            if let Some(symbol) = extract_enum(node, source, file, parent, exported) {
                out.push(symbol);
            }
        }
        "lexical_declaration" | "variable_declaration" => {
            extract_variable_functions(node, source, file, parent, exported, out);
        }
        _ => {}
    }
}

fn extract_variable_functions(
    node: Node<'_>,
    source: &str,
    file: &str,
    parent: Option<&str>,
    exported: bool,
    out: &mut Vec<Symbol>,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() != "variable_declarator" {
            continue;
        }
        let Some(value) = child.child_by_field_name("value") else {
            continue;
        };
        if !matches!(
            value.kind(),
            "arrow_function" | "function_expression" | "generator_function"
        ) {
            continue;
        }
        let name = field_text(child, "name", source).unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let qualified_name = qualify(parent, &name);
        let signature_tokens = signature_tokens(value, source);
        let body = value.child_by_field_name("body");
        let body_tokens = body
            .map(|n| body_tokens_with_locals(value, n, source))
            .unwrap_or_default();
        let signature_text = function_signature_text(&name, value, source);
        out.push(make_symbol(SymbolParts {
            kind: SymbolKind::Function,
            name: name.clone(),
            qualified_name,
            parent: parent.map(str::to_string),
            file: file.to_string(),
            range: range(child),
            signature_text,
            signature_tokens,
            body_tokens,
            is_public: exported && is_public_ts(node, &name),
        }));
    }
}

fn extract_function(
    node: Node<'_>,
    source: &str,
    file: &str,
    parent: Option<&str>,
    exported: bool,
) -> Option<Symbol> {
    let name = field_text(node, "name", source)?.to_string();
    let qualified_name = qualify(parent, &name);
    let signature_tokens = signature_tokens(node, source);
    let body_tokens = node
        .child_by_field_name("body")
        .map(|n| body_tokens_with_locals(node, n, source))
        .unwrap_or_default();
    let signature_text = function_signature_text(&name, node, source);
    Some(make_symbol(SymbolParts {
        kind: SymbolKind::Function,
        name: name.clone(),
        qualified_name,
        parent: parent.map(str::to_string),
        file: file.to_string(),
        range: range(node),
        signature_text,
        signature_tokens,
        body_tokens,
        is_public: exported && is_public_ts(node, &name),
    }))
}

fn extract_class(
    node: Node<'_>,
    source: &str,
    file: &str,
    parent: Option<&str>,
    exported: bool,
    out: &mut Vec<Symbol>,
) {
    let Some(name) = field_text(node, "name", source).map(str::to_string) else {
        return;
    };
    let qualified_name = qualify(parent, &name);
    let signature_tokens = class_signature_tokens(node, source);
    let body = node.child_by_field_name("body");
    let body_tokens = body
        .map(|n| {
            collect_tokens(
                n,
                source,
                &TokenOptions {
                    replace_identifiers: false,
                    skip_kinds: CLASS_BODY_SKIP,
                },
            )
        })
        .unwrap_or_default();
    let signature_text = class_signature_text(&name, node, source);
    let is_public = exported && is_public_ts(node, &name);
    out.push(make_symbol(SymbolParts {
        kind: SymbolKind::Class,
        name: name.clone(),
        qualified_name: qualified_name.clone(),
        parent: parent.map(str::to_string),
        file: file.to_string(),
        range: range(node),
        signature_text,
        signature_tokens,
        body_tokens,
        is_public,
    }));

    if let Some(body) = body {
        let mut cursor = body.walk();
        for child in body.children(&mut cursor) {
            if matches!(
                child.kind(),
                "method_definition" | "abstract_method_signature" | "method_signature"
            ) {
                if let Some(method) =
                    extract_method(child, source, file, &qualified_name, is_public)
                {
                    out.push(method);
                }
            } else if matches!(
                child.kind(),
                "public_field_definition" | "property_signature" | "field_definition"
            ) {
                if let Some(field) = extract_field(child, source, file, &qualified_name, is_public)
                {
                    out.push(field);
                }
            }
        }
    }
}

fn extract_method(
    node: Node<'_>,
    source: &str,
    file: &str,
    class_name: &str,
    class_public: bool,
) -> Option<Symbol> {
    let name = field_text(node, "name", source)?.to_string();
    let qualified_name = format!("{class_name}.{name}");
    let signature_tokens = signature_tokens(node, source);
    let body_tokens = node
        .child_by_field_name("body")
        .map(|n| body_tokens_with_locals(node, n, source))
        .unwrap_or_default();
    let signature_text = function_signature_text(&name, node, source);
    let is_public = class_public && !has_private_modifier(node, &name, source);
    Some(make_symbol(SymbolParts {
        kind: SymbolKind::Method,
        name,
        qualified_name,
        parent: Some(class_name.to_string()),
        file: file.to_string(),
        range: range(node),
        signature_text,
        signature_tokens,
        body_tokens,
        is_public,
    }))
}

fn extract_type_fields(
    node: Node<'_>,
    source: &str,
    file: &str,
    parent: &str,
    exported: bool,
    out: &mut Vec<Symbol>,
) {
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    let public = exported && is_public_ts(node, parent.rsplit('.').next().unwrap_or(parent));
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        if matches!(
            child.kind(),
            "public_field_definition" | "property_signature" | "field_definition"
        ) {
            if let Some(field) = extract_field(child, source, file, parent, public) {
                out.push(field);
            }
        }
    }
}

fn extract_field(
    node: Node<'_>,
    source: &str,
    file: &str,
    class_name: &str,
    class_public: bool,
) -> Option<Symbol> {
    let name = field_text(node, "name", source)
        .or_else(|| field_text(node, "property", source))?
        .to_string();
    if name.is_empty() {
        return None;
    }
    let qualified_name = format!("{class_name}.{name}");
    let signature_tokens = collect_tokens(node, source, &TokenOptions::NONE);
    let mut body_tokens: Vec<Token> = signature_tokens
        .iter()
        .filter(|token| token.text.as_ref() != name)
        .cloned()
        .collect();
    while body_tokens.len() < 6 {
        body_tokens.push(Token::new("field", "field", false));
    }
    let signature_text = node_text(node, source);
    let is_public = class_public && !has_private_modifier(node, &name, source);
    Some(make_symbol(SymbolParts {
        kind: SymbolKind::Field,
        name,
        qualified_name,
        parent: Some(class_name.to_string()),
        file: file.to_string(),
        range: range(node),
        signature_text,
        signature_tokens,
        body_tokens,
        is_public,
    }))
}

fn extract_interface(
    node: Node<'_>,
    source: &str,
    file: &str,
    parent: Option<&str>,
    exported: bool,
) -> Option<Symbol> {
    let name = field_text(node, "name", source)?.to_string();
    let qualified_name = qualify(parent, &name);
    let signature_tokens = class_signature_tokens(node, source);
    let body_tokens = node
        .child_by_field_name("body")
        .map(|n| collect_tokens(n, source, &TokenOptions::NONE))
        .unwrap_or_default();
    let signature_text = format!("interface {}{}", name, type_parameters_suffix(node, source));
    Some(make_symbol(SymbolParts {
        kind: SymbolKind::Interface,
        name: name.clone(),
        qualified_name,
        parent: parent.map(str::to_string),
        file: file.to_string(),
        range: range(node),
        signature_text,
        signature_tokens,
        body_tokens,
        is_public: exported && is_public_ts(node, &name),
    }))
}

fn extract_type_alias(
    node: Node<'_>,
    source: &str,
    file: &str,
    parent: Option<&str>,
    exported: bool,
) -> Option<Symbol> {
    let name = field_text(node, "name", source)?.to_string();
    let qualified_name = qualify(parent, &name);
    let signature_tokens = signature_tokens(node, source);
    let body_tokens = node
        .child_by_field_name("value")
        .map(|n| collect_tokens(n, source, &TokenOptions::NONE))
        .unwrap_or_default();
    let signature_text = format!("type {}{}", name, type_parameters_suffix(node, source));
    Some(make_symbol(SymbolParts {
        kind: SymbolKind::TypeAlias,
        name: name.clone(),
        qualified_name,
        parent: parent.map(str::to_string),
        file: file.to_string(),
        range: range(node),
        signature_text,
        signature_tokens,
        body_tokens,
        is_public: exported && is_public_ts(node, &name),
    }))
}

fn extract_enum(
    node: Node<'_>,
    source: &str,
    file: &str,
    parent: Option<&str>,
    exported: bool,
) -> Option<Symbol> {
    let name = field_text(node, "name", source)?.to_string();
    let qualified_name = qualify(parent, &name);
    let body_tokens = node
        .child_by_field_name("body")
        .map(|n| collect_tokens(n, source, &TokenOptions::NONE))
        .unwrap_or_default();
    Some(make_symbol(SymbolParts {
        kind: SymbolKind::Enum,
        name: name.clone(),
        qualified_name,
        parent: parent.map(str::to_string),
        file: file.to_string(),
        range: range(node),
        signature_text: format!("enum {name}"),
        signature_tokens: Vec::new(),
        body_tokens,
        is_public: exported && is_public_ts(node, &name),
    }))
}

fn signature_tokens(node: Node<'_>, source: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut parameter_names = Vec::new();
    if let Some(parameters) = node.child_by_field_name("parameters") {
        collect_parameter_bindings(parameters, source, &mut parameter_names);
    }
    if let Some(parameter) = node.child_by_field_name("parameter") {
        collect_pattern_bindings(parameter, source, &mut parameter_names);
    }
    let mut parameter_bindings = HashMap::new();
    insert_bindings(&mut parameter_bindings, parameter_names);

    for field in ["type_parameters", "return_type"] {
        if let Some(child) = node.child_by_field_name(field) {
            out.extend(collect_tokens(child, source, &TokenOptions::NONE));
        }
    }
    for field in ["parameters", "parameter"] {
        if let Some(child) = node.child_by_field_name(field) {
            out.extend(collect_tokens_with_local_hook(
                child,
                source,
                &TokenOptions::NONE,
                &mut parameter_bindings,
                |_, _| {},
            ));
        }
    }
    for child in named_children(node) {
        match child.kind() {
            "accessibility_modifier"
            | "override_modifier"
            | "decorator"
            | "static"
            | "async"
            | "abstract"
            | "readonly"
            | "declare"
            | "get"
            | "set" => {
                out.extend(collect_tokens(child, source, &TokenOptions::NONE));
            }
            _ => {}
        }
    }
    out
}

fn class_signature_tokens(node: Node<'_>, source: &str) -> Vec<Token> {
    let mut out = Vec::new();
    if let Some(child) = node.child_by_field_name("type_parameters") {
        out.extend(collect_tokens(child, source, &TokenOptions::SIGNATURE));
    }
    for child in named_children(node) {
        match child.kind() {
            "class_heritage" | "extends_type_clause" | "decorator" => {
                out.extend(collect_tokens(child, source, &TokenOptions::NONE));
            }
            _ => {}
        }
    }
    out
}

fn function_signature_text(name: &str, node: Node<'_>, source: &str) -> String {
    let type_params = field_text(node, "type_parameters", source).unwrap_or("");
    let params = if let Some(params) = field_text(node, "parameters", source) {
        params.to_string()
    } else if let Some(param) = field_text(node, "parameter", source) {
        format!("({param})")
    } else {
        "()".to_string()
    };
    let ret = field_text(node, "return_type", source).unwrap_or("");
    format!("{name}{type_params}{params}{ret}")
}

fn class_signature_text(name: &str, node: Node<'_>, source: &str) -> String {
    let type_params = type_parameters_suffix(node, source);
    let heritage = named_children(node)
        .into_iter()
        .find(|n| n.kind() == "class_heritage")
        .map(|n| node_text(n, source))
        .unwrap_or_default();
    if heritage.is_empty() {
        format!("class {name}{type_params}")
    } else {
        format!("class {name}{type_params} {heritage}")
    }
}

fn type_parameters_suffix(node: Node<'_>, source: &str) -> String {
    field_text(node, "type_parameters", source)
        .map(str::to_string)
        .unwrap_or_default()
}

fn has_private_modifier(node: Node<'_>, name: &str, source: &str) -> bool {
    if name.starts_with('#') {
        return true;
    }
    for child in named_children(node) {
        if child.kind() == "accessibility_modifier" {
            let text = child.utf8_text(source.as_bytes()).unwrap_or("");
            if matches!(text, "private" | "protected") {
                return true;
            }
        }
    }
    false
}

fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .filter(|child| child.is_named())
        .collect()
}

fn body_tokens_with_locals(function_node: Node<'_>, body: Node<'_>, source: &str) -> Vec<Token> {
    let mut locals = HashMap::new();
    let mut parameter_names = Vec::new();
    if let Some(parameters) = function_node.child_by_field_name("parameters") {
        collect_parameter_bindings(parameters, source, &mut parameter_names);
    }
    if let Some(parameter) = function_node.child_by_field_name("parameter") {
        collect_pattern_bindings(parameter, source, &mut parameter_names);
    }
    insert_bindings(&mut locals, parameter_names);

    collect_tokens_with_local_hook(
        body,
        source,
        &TokenOptions::NONE,
        &mut locals,
        |node, locals| {
            let mut names = Vec::new();
            match node.kind() {
                "variable_declarator" => {
                    if let Some(name) = node.child_by_field_name("name") {
                        collect_pattern_bindings(name, source, &mut names);
                    }
                }
                "catch_clause" => {
                    if let Some(parameter) = node.child_by_field_name("parameter") {
                        collect_pattern_bindings(parameter, source, &mut names);
                    }
                }
                "for_in_statement" => {
                    if let Some(left) = node.child_by_field_name("left") {
                        collect_pattern_bindings(left, source, &mut names);
                    }
                }
                "required_parameter" | "optional_parameter" => {
                    if let Some(pattern) = node
                        .child_by_field_name("pattern")
                        .or_else(|| node.child_by_field_name("name"))
                    {
                        collect_pattern_bindings(pattern, source, &mut names);
                    }
                }
                _ => {}
            }
            if !names.is_empty() {
                insert_bindings(locals, names);
            }
        },
    )
}

fn collect_parameter_bindings(node: Node<'_>, source: &str, names: &mut Vec<String>) {
    if matches!(node.kind(), "required_parameter" | "optional_parameter") {
        if let Some(pattern) = node
            .child_by_field_name("pattern")
            .or_else(|| node.child_by_field_name("name"))
        {
            collect_pattern_bindings(pattern, source, names);
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_parameter_bindings(child, source, names);
    }
}

fn collect_pattern_bindings(node: Node<'_>, source: &str, names: &mut Vec<String>) {
    match node.kind() {
        "identifier" | "shorthand_property_identifier_pattern" => {
            if let Ok(text) = node.utf8_text(source.as_bytes()) {
                if !text.is_empty() {
                    names.push(text.to_string());
                }
            }
            return;
        }
        "type_annotation" | "type_arguments" | "type_parameters" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_pattern_bindings(child, source, names);
    }
}

fn qualify(parent: Option<&str>, name: &str) -> String {
    match parent {
        Some(parent) => format!("{parent}.{name}"),
        None => name.to_string(),
    }
}
