use std::collections::HashMap;

use rayon::prelude::*;
use sd_core::model::{FileUnit, Language, ParseQuality, Symbol, SymbolKind, Token};
use tree_sitter::{Node, Parser};

use crate::common::{
    collect_tokens, collect_tokens_with_local_hook, field_text, is_public_python, make_symbol,
    node_text, range, SymbolParts, TokenOptions,
};

const CLASS_BODY_SKIP: &[&str] = &[
    "function_definition",
    "decorated_definition",
    "class_definition",
    "expression_statement",
];

pub fn parse(path: &str, source: &str) -> FileUnit {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .expect("failed to load Python grammar");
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
                walk_top_level(*child, source, path, None, &mut out);
                out
            })
            .collect::<Vec<Vec<Symbol>>>()
            .into_iter()
            .flatten()
            .collect()
    } else {
        let mut out = Vec::new();
        for child in top_level {
            walk_top_level(child, source, path, None, &mut out);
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
    FileUnit::new(
        path,
        Language::Python,
        source,
        symbols,
        parse_quality,
        Vec::new(),
    )
}

fn walk_top_level(
    node: Node<'_>,
    source: &str,
    file: &str,
    parent: Option<&str>,
    out: &mut Vec<Symbol>,
) {
    match node.kind() {
        "function_definition" => {
            if let Some(symbol) = extract_function(node, node, &[], source, file, parent) {
                out.push(symbol);
            }
        }
        "class_definition" => {
            extract_class(node, node, &[], source, file, parent, out);
        }
        "decorated_definition" => {
            let decorators = collect_decorators(node);
            if let Some(def) = node.child_by_field_name("definition") {
                match def.kind() {
                    "function_definition" => {
                        if let Some(symbol) =
                            extract_function(def, node, &decorators, source, file, parent)
                        {
                            out.push(symbol);
                        }
                    }
                    "class_definition" => {
                        extract_class(def, node, &decorators, source, file, parent, out);
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn extract_function(
    node: Node<'_>,
    range_node: Node<'_>,
    decorators: &[Node<'_>],
    source: &str,
    file: &str,
    parent: Option<&str>,
) -> Option<Symbol> {
    let name = field_text(node, "name", source)?.to_string();
    let qualified_name = qualify(parent, &name);
    let signature_tokens = signature_tokens(node, decorators, source);
    let locals = local_names(node, source);
    let body_tokens = node
        .child_by_field_name("body")
        .map(|n| {
            collect_tokens_with_local_hook(
                n,
                source,
                &TokenOptions::NONE,
                &mut locals.clone(),
                |_, _| {},
            )
        })
        .unwrap_or_default();
    let signature_text = function_signature_text(&name, node, decorators, source);
    Some(make_symbol(SymbolParts {
        kind: if parent.is_some() {
            SymbolKind::Method
        } else {
            SymbolKind::Function
        },
        name: name.clone(),
        qualified_name,
        parent: parent.map(str::to_string),
        file: file.to_string(),
        range: range(range_node),
        signature_text,
        signature_tokens,
        body_tokens,
        is_public: is_public_python(node, &name),
    }))
}

fn extract_class(
    node: Node<'_>,
    range_node: Node<'_>,
    decorators: &[Node<'_>],
    source: &str,
    file: &str,
    parent: Option<&str>,
    out: &mut Vec<Symbol>,
) {
    let Some(name) = field_text(node, "name", source).map(str::to_string) else {
        return;
    };
    let qualified_name = qualify(parent, &name);
    let signature_tokens = class_signature_tokens(node, decorators, source);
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
    let signature_text = class_signature_text(&name, node, decorators, source);
    let class_public = is_public_python(node, &name);
    out.push(make_symbol(SymbolParts {
        kind: SymbolKind::Class,
        name: name.clone(),
        qualified_name: qualified_name.clone(),
        parent: parent.map(str::to_string),
        file: file.to_string(),
        range: range(range_node),
        signature_text,
        signature_tokens,
        body_tokens,
        is_public: class_public,
    }));

    if let Some(body) = body {
        let mut cursor = body.walk();
        for child in body.children(&mut cursor) {
            match child.kind() {
                "function_definition" => {
                    if let Some(method) =
                        extract_function(child, child, &[], source, file, Some(&qualified_name))
                    {
                        out.push(method);
                    }
                }
                "decorated_definition" => {
                    let method_decorators = collect_decorators(child);
                    if let Some(def) = child.child_by_field_name("definition") {
                        if def.kind() == "function_definition" {
                            if let Some(method) = extract_function(
                                def,
                                child,
                                &method_decorators,
                                source,
                                file,
                                Some(&qualified_name),
                            ) {
                                out.push(method);
                            }
                        }
                    }
                }
                "expression_statement" => {
                    if let Some(field) = extract_class_field(child, source, file, &qualified_name) {
                        out.push(field);
                    }
                }
                _ => {}
            }
        }
    }
}

fn extract_class_field(
    node: Node<'_>,
    source: &str,
    file: &str,
    class_name: &str,
) -> Option<Symbol> {
    let assignment = node
        .named_child(0)
        .filter(|child| child.kind() == "assignment")?;
    let left = assignment.child_by_field_name("left")?;
    if left.kind() != "identifier" {
        return None;
    }
    let name = node_text(left, source);
    if name.is_empty() {
        return None;
    }
    let qualified_name = format!("{class_name}.{name}");
    let signature_tokens = collect_tokens(assignment, source, &TokenOptions::NONE);
    let mut body_tokens: Vec<Token> = signature_tokens
        .iter()
        .filter(|token| token.text.as_ref() != name)
        .cloned()
        .collect();
    while body_tokens.len() < 6 {
        body_tokens.push(Token::new("field", "field", false));
    }
    Some(make_symbol(SymbolParts {
        kind: SymbolKind::Field,
        name: name.clone(),
        qualified_name,
        parent: Some(class_name.to_string()),
        file: file.to_string(),
        range: range(node),
        signature_text: node_text(assignment, source),
        signature_tokens,
        body_tokens,
        is_public: !name.starts_with('_'),
    }))
}

fn signature_tokens(node: Node<'_>, decorators: &[Node<'_>], source: &str) -> Vec<Token> {
    let mut out = Vec::new();
    for child in all_children(node) {
        if child.kind() == "async" {
            out.extend(collect_tokens(child, source, &TokenOptions::NONE));
        }
    }
    for field in ["type_parameters", "parameters", "return_type"] {
        if let Some(child) = node.child_by_field_name(field) {
            out.extend(collect_tokens(child, source, &TokenOptions::NONE));
        }
    }
    for decorator in decorators {
        out.extend(collect_tokens(*decorator, source, &TokenOptions::NONE));
    }
    out
}

fn class_signature_tokens(node: Node<'_>, decorators: &[Node<'_>], source: &str) -> Vec<Token> {
    let mut out = Vec::new();
    for field in ["type_parameters", "superclasses"] {
        if let Some(child) = node.child_by_field_name(field) {
            out.extend(collect_tokens(child, source, &TokenOptions::NONE));
        }
    }
    for decorator in decorators {
        out.extend(collect_tokens(*decorator, source, &TokenOptions::NONE));
    }
    out
}

fn function_signature_text(
    name: &str,
    node: Node<'_>,
    decorators: &[Node<'_>],
    source: &str,
) -> String {
    let is_async = all_children(node).iter().any(|n| n.kind() == "async");
    let type_params = field_text(node, "type_parameters", source).unwrap_or("");
    let params = field_text(node, "parameters", source).unwrap_or("()");
    let ret = field_text(node, "return_type", source).unwrap_or("");
    let dec = decorators
        .iter()
        .map(|d| node_text(*d, source))
        .collect::<Vec<_>>()
        .join(" ");
    let async_prefix = if is_async { "async " } else { "" };
    let core = format!("{async_prefix}{name}{type_params}{params}{ret}");
    if dec.is_empty() {
        core
    } else {
        format!("{dec} {core}")
    }
}

fn class_signature_text(
    name: &str,
    node: Node<'_>,
    decorators: &[Node<'_>],
    source: &str,
) -> String {
    let type_params = field_text(node, "type_parameters", source).unwrap_or("");
    let supers = field_text(node, "superclasses", source).unwrap_or("");
    let dec = decorators
        .iter()
        .map(|d| node_text(*d, source))
        .collect::<Vec<_>>()
        .join(" ");
    let core = format!("class {name}{type_params}{supers}");
    if dec.is_empty() {
        core
    } else {
        format!("{dec} {core}")
    }
}

fn collect_decorators(node: Node<'_>) -> Vec<Node<'_>> {
    named_children(node)
        .into_iter()
        .filter(|child| child.kind() == "decorator")
        .collect()
}

fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    all_children(node)
        .into_iter()
        .filter(|child| child.is_named())
        .collect()
}

fn all_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).collect()
}

fn local_names(function_node: Node<'_>, source: &str) -> HashMap<String, String> {
    let mut names = Vec::new();
    if let Some(parameters) = function_node.child_by_field_name("parameters") {
        collect_parameter_bindings(parameters, source, &mut names);
    }
    if let Some(body) = function_node.child_by_field_name("body") {
        collect_declaration_bindings(body, source, &mut names);
    }
    let mut globals = Vec::new();
    if let Some(body) = function_node.child_by_field_name("body") {
        collect_global_names(body, source, &mut globals);
    }
    let mut map = canonicalize(names);
    for name in globals {
        map.remove(&name);
    }
    map
}

fn collect_parameter_bindings(node: Node<'_>, source: &str, names: &mut Vec<String>) {
    match node.kind() {
        "identifier" => push_name(node, source, names),
        "default_parameter" | "typed_default_parameter" => {
            if let Some(name) = node.child_by_field_name("name") {
                collect_binding(name, source, names);
            }
        }
        "typed_parameter" => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if child.kind() != "type" {
                    collect_binding(child, source, names);
                }
            }
        }
        "list_splat_pattern" | "dictionary_splat_pattern" => {
            collect_binding(node, source, names);
        }
        "parameters" | "lambda_parameters" => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect_parameter_bindings(child, source, names);
            }
        }
        _ => {}
    }
}

fn collect_declaration_bindings(node: Node<'_>, source: &str, names: &mut Vec<String>) {
    match node.kind() {
        "assignment" => {
            if let Some(left) = node.child_by_field_name("left") {
                collect_binding(left, source, names);
            }
        }
        "for_statement" | "for_in_clause" => {
            if let Some(left) = node.child_by_field_name("left") {
                collect_binding(left, source, names);
            }
        }
        "named_expression" => {
            if let Some(name) = node.child_by_field_name("name") {
                collect_binding(name, source, names);
            }
        }
        "except_clause" => {
            if let Some(alias) = node.child_by_field_name("alias") {
                collect_binding(alias, source, names);
            }
        }
        "as_pattern" => {
            if let Some(alias) = node.child_by_field_name("alias") {
                collect_binding(alias, source, names);
            }
        }
        "lambda" => {
            if let Some(parameters) = node.child_by_field_name("parameters") {
                collect_parameter_bindings(parameters, source, names);
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_declaration_bindings(child, source, names);
    }
}

fn collect_binding(node: Node<'_>, source: &str, names: &mut Vec<String>) {
    match node.kind() {
        "identifier" => push_name(node, source, names),
        "list_splat_pattern" | "dictionary_splat_pattern" => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if child.kind() == "identifier" {
                    push_name(child, source, names);
                }
            }
        }
        "pattern_list" | "tuple_pattern" | "list_pattern" | "parenthesized_expression" => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect_binding(child, source, names);
            }
        }
        "as_pattern" => {
            if let Some(alias) = node.child_by_field_name("alias") {
                collect_binding(alias, source, names);
            }
        }
        "attribute" | "subscript" => {}
        _ => {}
    }
}

fn collect_global_names(node: Node<'_>, source: &str, names: &mut Vec<String>) {
    if matches!(node.kind(), "global_statement" | "nonlocal_statement") {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "identifier" {
                push_name(child, source, names);
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_global_names(child, source, names);
    }
}

fn push_name(node: Node<'_>, source: &str, names: &mut Vec<String>) {
    if let Ok(text) = node.utf8_text(source.as_bytes()) {
        if !text.is_empty() {
            names.push(text.to_string());
        }
    }
}

fn canonicalize(names: Vec<String>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for name in names {
        let next = map.len();
        map.entry(name).or_insert_with(|| format!("$v{next}"));
    }
    map
}

fn qualify(parent: Option<&str>, name: &str) -> String {
    match parent {
        Some(parent) => format!("{parent}.{name}"),
        None => name.to_string(),
    }
}
