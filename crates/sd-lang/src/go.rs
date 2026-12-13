use std::collections::HashMap;

use rayon::prelude::*;
use sd_core::model::{FileUnit, Language, ParseQuality, Symbol, SymbolKind, Token};
use tree_sitter::{Node, Parser};

use crate::common::{
    collect_tokens, collect_tokens_with_local_hook, field_text, insert_bindings, is_public_go,
    make_symbol, node_text, range, SymbolParts, TokenOptions,
};

pub fn parse(path: &str, source: &str) -> FileUnit {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_go::LANGUAGE.into())
        .expect("failed to load Go grammar");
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
                walk_top_level(*child, source, path, &mut out);
                out
            })
            .collect::<Vec<Vec<Symbol>>>()
            .into_iter()
            .flatten()
            .collect()
    } else {
        let mut out = Vec::new();
        for child in top_level {
            walk_top_level(child, source, path, &mut out);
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
        Language::Go,
        source,
        symbols,
        parse_quality,
        Vec::new(),
    )
}

fn walk_top_level(node: Node<'_>, source: &str, file: &str, out: &mut Vec<Symbol>) {
    match node.kind() {
        "function_declaration" => {
            if let Some(symbol) = extract_function(node, source, file) {
                out.push(symbol);
            }
        }
        "method_declaration" => {
            if let Some(symbol) = extract_method(node, source, file) {
                out.push(symbol);
            }
        }
        "type_declaration" => {
            for child in named_children(node) {
                if matches!(child.kind(), "type_spec" | "type_alias") {
                    if let Some(symbol) = extract_type(child, source, file) {
                        let parent = symbol.qualified_name.clone();
                        out.push(symbol);
                        extract_fields(child, source, file, &parent, out);
                    }
                }
            }
        }
        "const_declaration" | "var_declaration" => {
            extract_values(node, source, file, out);
        }
        _ => {}
    }
}

fn extract_function(node: Node<'_>, source: &str, file: &str) -> Option<Symbol> {
    let name = field_text(node, "name", source)?.to_string();
    let signature_tokens = signature_tokens(node, source, false);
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
    let signature_text = function_signature_text(&name, node, source, None);
    Some(make_symbol(SymbolParts {
        kind: SymbolKind::Function,
        name: name.clone(),
        qualified_name: name.clone(),
        parent: None,
        file: file.to_string(),
        range: range(node),
        signature_text,
        signature_tokens,
        body_tokens,
        is_public: is_public_go(&name),
    }))
}

fn extract_method(node: Node<'_>, source: &str, file: &str) -> Option<Symbol> {
    let name = field_text(node, "name", source)?.to_string();
    let receiver = receiver_type(node, source);
    let qualified_name = match &receiver {
        Some(receiver) => format!("{receiver}.{name}"),
        None => name.clone(),
    };
    let signature_tokens = signature_tokens(node, source, true);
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
    let receiver_text = field_text(node, "receiver", source);
    let signature_text = function_signature_text(&name, node, source, receiver_text);
    Some(make_symbol(SymbolParts {
        kind: SymbolKind::Method,
        name: name.clone(),
        qualified_name,
        parent: receiver,
        file: file.to_string(),
        range: range(node),
        signature_text,
        signature_tokens,
        body_tokens,
        is_public: is_public_go(&name),
    }))
}

fn extract_type(node: Node<'_>, source: &str, file: &str) -> Option<Symbol> {
    let name = field_text(node, "name", source)?.to_string();
    let ty = node.child_by_field_name("type");
    let kind = match ty.map(|n| n.kind()) {
        Some("struct_type") => SymbolKind::Struct,
        Some("interface_type") => SymbolKind::Interface,
        _ => SymbolKind::TypeAlias,
    };
    let signature_tokens = signature_tokens(node, source, false);
    let body_tokens = vec![Token::new("type", "type", false)];
    let type_params = field_text(node, "type_parameters", source).unwrap_or("");
    let kind_word = match kind {
        SymbolKind::Struct => "struct",
        SymbolKind::Interface => "interface",
        _ => "type",
    };
    Some(make_symbol(SymbolParts {
        kind,
        name: name.clone(),
        qualified_name: name.clone(),
        parent: None,
        file: file.to_string(),
        range: range(node),
        signature_text: format!("type {name}{type_params} {kind_word}"),
        signature_tokens,
        body_tokens,
        is_public: is_public_go(&name),
    }))
}

fn extract_fields(
    type_spec: Node<'_>,
    source: &str,
    file: &str,
    parent: &str,
    out: &mut Vec<Symbol>,
) {
    let Some(ty) = type_spec.child_by_field_name("type") else {
        return;
    };
    if ty.kind() != "struct_type" {
        return;
    }
    let mut type_cursor = ty.walk();
    let Some(fields) = ty
        .children(&mut type_cursor)
        .find(|child| child.kind() == "field_declaration_list")
    else {
        return;
    };
    let mut cursor = fields.walk();
    for field in fields.children(&mut cursor) {
        if field.kind() != "field_declaration" {
            continue;
        }
        let Some(name) = field_text(field, "name", source) else {
            continue;
        };
        let name = name.to_string();
        let qualified_name = format!("{parent}.{name}");
        let mut signature_tokens = Vec::new();
        if let Some(field_type) = field.child_by_field_name("type") {
            signature_tokens.extend(collect_tokens(field_type, source, &TokenOptions::NONE));
        }
        let body_tokens = vec![Token::new("field", "go", false)];
        out.push(make_symbol(SymbolParts {
            kind: SymbolKind::Field,
            name: name.clone(),
            qualified_name,
            parent: Some(parent.to_string()),
            file: file.to_string(),
            range: range(field),
            signature_text: node_text(field, source),
            signature_tokens,
            body_tokens,
            is_public: is_public_go(&name),
        }));
    }
}

fn extract_values(node: Node<'_>, source: &str, file: &str, out: &mut Vec<Symbol>) {
    let is_const = node.kind() == "const_declaration";
    for child in named_children(node) {
        match child.kind() {
            "const_spec" | "var_spec" => {
                if let Some(symbol) = extract_value_spec(child, source, file, is_const) {
                    out.push(symbol);
                }
            }
            "var_spec_list" => {
                for spec in named_children(child) {
                    if spec.kind() == "var_spec" {
                        if let Some(symbol) = extract_value_spec(spec, source, file, false) {
                            out.push(symbol);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn extract_value_spec(node: Node<'_>, source: &str, file: &str, is_const: bool) -> Option<Symbol> {
    let name = field_text(node, "name", source)?.to_string();
    let ty = node.child_by_field_name("type");
    let value = node.child_by_field_name("value");
    let mut signature_tokens = Vec::new();
    if let Some(ty) = ty {
        signature_tokens.extend(collect_tokens(ty, source, &TokenOptions::SIGNATURE));
    }
    let body_tokens = value
        .or(ty)
        .map(|n| collect_tokens(n, source, &TokenOptions::NONE))
        .unwrap_or_default();
    let kind = if is_const {
        SymbolKind::Const
    } else {
        SymbolKind::Var
    };
    let type_text = ty.map(|n| node_text(n, source)).unwrap_or_default();
    Some(make_symbol(SymbolParts {
        kind,
        name: name.clone(),
        qualified_name: name.clone(),
        parent: None,
        file: file.to_string(),
        range: range(node),
        signature_text: format!("{} {name} {type_text}", kind.as_str()),
        signature_tokens,
        body_tokens,
        is_public: is_public_go(&name),
    }))
}

fn signature_tokens(node: Node<'_>, source: &str, method: bool) -> Vec<Token> {
    let mut out = Vec::new();
    let mut parameter_names = Vec::new();
    if method {
        if let Some(receiver) = node.child_by_field_name("receiver") {
            collect_parameter_names(receiver, source, &mut parameter_names);
        }
    }
    if let Some(parameters) = node.child_by_field_name("parameters") {
        collect_parameter_names(parameters, source, &mut parameter_names);
    }
    let mut parameter_bindings = HashMap::new();
    insert_bindings(&mut parameter_bindings, parameter_names);

    if let Some(type_parameters) = node.child_by_field_name("type_parameters") {
        out.extend(collect_tokens(type_parameters, source, &TokenOptions::NONE));
    }
    if let Some(result) = node.child_by_field_name("result") {
        out.extend(collect_tokens(result, source, &TokenOptions::NONE));
    }
    if method {
        if let Some(receiver) = node.child_by_field_name("receiver") {
            out.extend(collect_tokens_with_local_hook(
                receiver,
                source,
                &TokenOptions::NONE,
                &mut parameter_bindings,
                |_, _| {},
            ));
        }
    }
    if let Some(parameters) = node.child_by_field_name("parameters") {
        out.extend(collect_tokens_with_local_hook(
            parameters,
            source,
            &TokenOptions::NONE,
            &mut parameter_bindings,
            |_, _| {},
        ));
    }
    out
}

fn function_signature_text(
    name: &str,
    node: Node<'_>,
    source: &str,
    receiver: Option<&str>,
) -> String {
    let type_params = field_text(node, "type_parameters", source).unwrap_or("");
    let params = field_text(node, "parameters", source).unwrap_or("()");
    let result = field_text(node, "result", source).unwrap_or("");
    let recv = receiver
        .map(|receiver| format!("{receiver} "))
        .unwrap_or_default();
    if result.is_empty() {
        format!("func {recv}{name}{type_params}{params}")
    } else {
        format!("func {recv}{name}{type_params}{params} {result}")
    }
}

fn local_names(function_node: Node<'_>, source: &str) -> HashMap<String, String> {
    let mut names = Vec::new();
    if let Some(receiver) = function_node.child_by_field_name("receiver") {
        collect_parameter_names(receiver, source, &mut names);
    }
    if let Some(parameters) = function_node.child_by_field_name("parameters") {
        collect_parameter_names(parameters, source, &mut names);
    }
    if let Some(body) = function_node.child_by_field_name("body") {
        collect_declaration_bindings(body, source, &mut names);
    }
    canonicalize(names)
}

fn collect_parameter_names(node: Node<'_>, source: &str, names: &mut Vec<String>) {
    match node.kind() {
        "parameter_declaration" | "variadic_parameter_declaration" => {
            for child in named_children(node) {
                if child.kind() == "identifier" {
                    push_name(child, source, names);
                }
            }
        }
        "parameter_list" => {
            for child in named_children(node) {
                collect_parameter_names(child, source, names);
            }
        }
        _ => {}
    }
}

fn collect_declaration_bindings(node: Node<'_>, source: &str, names: &mut Vec<String>) {
    match node.kind() {
        "short_var_declaration" | "range_clause" => {
            if let Some(left) = node.child_by_field_name("left") {
                collect_identifiers(left, source, names);
            }
        }
        "var_spec" | "const_spec" => {
            if let Some(name) = node.child_by_field_name("name") {
                collect_identifiers(name, source, names);
            }
        }
        _ => {}
    }
    for child in named_children(node) {
        collect_declaration_bindings(child, source, names);
    }
}

fn collect_identifiers(node: Node<'_>, source: &str, names: &mut Vec<String>) {
    if node.kind() == "identifier" {
        push_name(node, source, names);
        return;
    }
    for child in named_children(node) {
        collect_identifiers(child, source, names);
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

fn receiver_type(node: Node<'_>, source: &str) -> Option<String> {
    let receiver = node.child_by_field_name("receiver")?;
    for child in named_children(receiver) {
        if matches!(
            child.kind(),
            "parameter_declaration" | "variadic_parameter_declaration"
        ) {
            if let Some(ty) = child.child_by_field_name("type") {
                return find_type_identifier(ty, source);
            }
        }
    }
    None
}

fn find_type_identifier(node: Node<'_>, source: &str) -> Option<String> {
    if node.kind() == "type_identifier" {
        return Some(node_text(node, source));
    }
    for child in named_children(node) {
        if let Some(found) = find_type_identifier(child, source) {
            return Some(found);
        }
    }
    None
}

fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .filter(|child| child.is_named())
        .collect()
}
