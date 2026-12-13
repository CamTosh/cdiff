//! Shared extraction logic for languages whose declarations map cleanly onto a
//! C-like shape. Every language here is still parsed by its own tree-sitter
//! grammar (`tree_sitter_c`, `tree_sitter_cpp`, `tree_sitter_rust`, ...); this
//! module only shares traversal and symbol-building rules.

use std::collections::{HashMap, HashSet};

use sd_core::model::{FileUnit, Language, ParseQuality, Symbol, SymbolKind, Token};
use tree_sitter::{Node, Parser};

use crate::common::{
    collect_tokens, field_text, make_symbol, node_text, range, SymbolParts, TokenOptions,
};

pub fn parse(language: Language, path: &str, source: &str) -> FileUnit {
    let grammar = grammar(language);
    let mut parser = Parser::new();
    parser
        .set_language(&grammar)
        .expect("failed to load grammar");
    let tree = parser
        .parse(source, None)
        .expect("tree-sitter returned no tree");
    let root = tree.root_node();
    let mut symbols = Vec::new();
    walk(root, language, source, path, None, &mut symbols);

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

fn grammar(language: Language) -> tree_sitter::Language {
    match language {
        Language::Rust => tree_sitter_rust::LANGUAGE.into(),
        Language::Php => tree_sitter_php::LANGUAGE_PHP.into(),
        Language::C => tree_sitter_c::LANGUAGE.into(),
        Language::Cpp => tree_sitter_cpp::LANGUAGE.into(),
        Language::Zig => tree_sitter_zig::LANGUAGE.into(),
        Language::Java => tree_sitter_java::LANGUAGE.into(),
        Language::CSharp => tree_sitter_c_sharp::LANGUAGE.into(),
        Language::Swift => tree_sitter_swift::LANGUAGE.into(),
        Language::Ruby => tree_sitter_ruby::LANGUAGE.into(),
        Language::Bash => tree_sitter_bash::LANGUAGE.into(),
        _ => unreachable!("clike parser called for {language:?}"),
    }
}

#[derive(Clone)]
struct Parent {
    name: String,
    is_type: bool,
}

fn walk(
    node: Node<'_>,
    language: Language,
    source: &str,
    file: &str,
    parent: Option<&Parent>,
    out: &mut Vec<Symbol>,
) {
    if language == Language::Swift
        && node.kind() == "class_declaration"
        && field_text(node, "declaration_kind", source) == Some("extension")
    {
        if let Some((name, _)) = declaration_name(language, node, source) {
            let parent = Parent {
                name,
                is_type: true,
            };
            if let Some(body) = node.child_by_field_name("body") {
                walk_children(body, language, source, file, Some(&parent), out);
            }
        }
        return;
    }

    if language == Language::Zig && node.kind() == "variable_declaration" {
        if let Some((kind, container_name, container)) = zig_container(node, source) {
            if let Some(mut symbol) = extract_symbol(
                language,
                container,
                kind,
                source,
                file,
                parent,
                Some(container_name),
            ) {
                symbol.is_public = node_text(node, source).trim_start().starts_with("pub ");
                let parent = Parent {
                    name: symbol.qualified_name.clone(),
                    is_type: true,
                };
                out.push(symbol);
                walk_children(container, language, source, file, Some(&parent), out);
            }
            return;
        }
    }

    if let Some(kind) = classify(
        language,
        node,
        source,
        parent.map(|p| p.is_type).unwrap_or(false),
    ) {
        if let Some(symbol) = extract_symbol(language, node, kind, source, file, parent, None) {
            let is_type = is_type_kind(kind);
            let parent = Parent {
                name: symbol.qualified_name.clone(),
                is_type,
            };
            out.push(symbol);
            if is_type {
                if let Some(body) = node.child_by_field_name("body") {
                    walk_children(body, language, source, file, Some(&parent), out);
                } else if language == Language::Zig {
                    walk_children(node, language, source, file, Some(&parent), out);
                }
            }
        }
        return;
    }

    if should_recurse(language, node.kind()) {
        let container = container_parent(node, source);
        let next = container.as_ref().or(parent);
        if let Some(body) = node.child_by_field_name("body") {
            walk_children(body, language, source, file, next, out);
        } else {
            walk_children(node, language, source, file, next, out);
        }
    }
}

fn walk_children(
    node: Node<'_>,
    language: Language,
    source: &str,
    file: &str,
    parent: Option<&Parent>,
    out: &mut Vec<Symbol>,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk(child, language, source, file, parent, out);
    }
}

fn container_parent(node: Node<'_>, source: &str) -> Option<Parent> {
    match node.kind() {
        "impl_item" => field_text(node, "type", source)
            .or_else(|| field_text(node, "name", source))
            .map(|name| Parent {
                name: name.to_string(),
                is_type: true,
            }),
        "mod_item"
        | "namespace_definition"
        | "namespace_declaration"
        | "file_scoped_namespace_declaration" => {
            field_text(node, "name", source).map(|name| Parent {
                name: name.to_string(),
                is_type: false,
            })
        }
        _ => None,
    }
}

fn should_recurse(language: Language, kind: &str) -> bool {
    match language {
        Language::Rust => matches!(
            kind,
            "source_file"
                | "declaration_list"
                | "impl_item"
                | "mod_item"
                | "extern_mod_declaration"
        ),
        Language::C | Language::Cpp => matches!(
            kind,
            "translation_unit"
                | "declaration_list"
                | "namespace_definition"
                | "linkage_specification"
                | "template_declaration"
                | "field_declaration_list"
                | "type_definition"
        ),
        Language::Java => matches!(
            kind,
            "program"
                | "class_body"
                | "interface_body"
                | "enum_body"
                | "annotation_type_body"
                | "record_body"
        ),
        Language::CSharp => matches!(
            kind,
            "compilation_unit"
                | "declaration_list"
                | "namespace_declaration"
                | "file_scoped_namespace_declaration"
                | "enum_member_declaration_list"
        ),
        Language::Php => matches!(
            kind,
            "program" | "declaration_list" | "namespace_definition" | "enum_declaration_list"
        ),
        Language::Swift => matches!(
            kind,
            "source_file" | "class_body" | "protocol_body" | "enum_class_body"
        ),
        Language::Zig => matches!(
            kind,
            "source_file"
                | "block"
                | "struct_declaration"
                | "enum_declaration"
                | "union_declaration"
                | "opaque_declaration"
        ),
        Language::Ruby => matches!(kind, "program" | "body_statement" | "singleton_class"),
        Language::Bash => matches!(kind, "program"),
        _ => false,
    }
}

fn classify(
    language: Language,
    node: Node<'_>,
    source: &str,
    parent_is_type: bool,
) -> Option<SymbolKind> {
    let kind = node.kind();
    match language {
        Language::Rust => match kind {
            "function_item" => Some(if parent_is_type {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }),
            "function_signature_item" => Some(SymbolKind::Method),
            "struct_item" | "union_item" => Some(SymbolKind::Struct),
            "enum_item" => Some(SymbolKind::Enum),
            "trait_item" => Some(SymbolKind::Interface),
            "type_item" => Some(SymbolKind::TypeAlias),
            "field_declaration" if parent_is_type => Some(SymbolKind::Field),
            _ => None,
        },
        Language::C => match kind {
            "function_definition" => Some(SymbolKind::Function),
            "field_declaration" if parent_is_type => Some(SymbolKind::Field),
            "struct_specifier" | "union_specifier"
                if node.child_by_field_name("body").is_some() =>
            {
                Some(SymbolKind::Struct)
            }
            "enum_specifier" if node.child_by_field_name("body").is_some() => {
                Some(SymbolKind::Enum)
            }
            _ => None,
        },
        Language::Cpp => match kind {
            "function_definition" => {
                let scoped = node
                    .child_by_field_name("declarator")
                    .and_then(|decl| declarator_text(decl, source))
                    .map(|text| text.contains("::"))
                    .unwrap_or(false);
                Some(if parent_is_type || scoped {
                    SymbolKind::Method
                } else {
                    SymbolKind::Function
                })
            }
            "class_specifier" if node.child_by_field_name("body").is_some() => {
                Some(SymbolKind::Class)
            }
            "struct_specifier" | "union_specifier"
                if node.child_by_field_name("body").is_some() =>
            {
                Some(SymbolKind::Struct)
            }
            "enum_specifier" if node.child_by_field_name("body").is_some() => {
                Some(SymbolKind::Enum)
            }
            "alias_declaration" => Some(SymbolKind::TypeAlias),
            "field_declaration" if parent_is_type && is_cpp_method(node) => {
                Some(SymbolKind::Method)
            }
            "field_declaration" if parent_is_type => Some(SymbolKind::Field),
            _ => None,
        },
        Language::Java => match kind {
            "class_declaration" | "record_declaration" => Some(SymbolKind::Class),
            "interface_declaration" | "annotation_type_declaration" => Some(SymbolKind::Interface),
            "enum_declaration" => Some(SymbolKind::Enum),
            "method_declaration"
            | "constructor_declaration"
            | "compact_constructor_declaration" => Some(SymbolKind::Method),
            "field_declaration" if parent_is_type => Some(SymbolKind::Field),
            _ => None,
        },
        Language::CSharp => match kind {
            "class_declaration" | "record_declaration" => Some(SymbolKind::Class),
            "interface_declaration" => Some(SymbolKind::Interface),
            "struct_declaration" => Some(SymbolKind::Struct),
            "enum_declaration" => Some(SymbolKind::Enum),
            "method_declaration"
            | "constructor_declaration"
            | "destructor_declaration"
            | "local_function_statement" => Some(SymbolKind::Method),
            "delegate_declaration" => Some(SymbolKind::TypeAlias),
            "field_declaration" | "property_declaration" if parent_is_type => {
                Some(SymbolKind::Field)
            }
            _ => None,
        },
        Language::Php => match kind {
            "class_declaration" => Some(SymbolKind::Class),
            "interface_declaration" | "trait_declaration" => Some(SymbolKind::Interface),
            "enum_declaration" => Some(SymbolKind::Enum),
            "function_definition" => Some(SymbolKind::Function),
            "method_declaration" => Some(SymbolKind::Method),
            "property_declaration" if parent_is_type => Some(SymbolKind::Field),
            _ => None,
        },
        Language::Swift => match kind {
            "class_declaration" => match field_text(node, "declaration_kind", source) {
                Some("struct") => Some(SymbolKind::Struct),
                Some("enum") => Some(SymbolKind::Enum),
                Some("extension") => None,
                _ => Some(SymbolKind::Class),
            },
            "protocol_declaration" => Some(SymbolKind::Interface),
            "typealias_declaration" => Some(SymbolKind::TypeAlias),
            "function_declaration" => Some(if parent_is_type {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }),
            "init_declaration" | "subscript_declaration" | "protocol_function_declaration" => {
                Some(SymbolKind::Method)
            }
            "property_declaration" if parent_is_type => Some(SymbolKind::Field),
            _ => None,
        },
        Language::Zig => match kind {
            "function_declaration" => Some(if parent_is_type {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }),
            "container_field" if parent_is_type => Some(SymbolKind::Field),
            _ => None,
        },
        Language::Ruby => match kind {
            "class" => Some(SymbolKind::Class),
            "module" => Some(SymbolKind::Module),
            "method" | "singleton_method" => Some(if parent_is_type {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }),
            _ => None,
        },
        Language::Bash => match kind {
            "function_definition" => Some(SymbolKind::Function),
            _ => None,
        },
        _ => None,
    }
}

fn is_type_kind(kind: SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::Class
            | SymbolKind::Interface
            | SymbolKind::Struct
            | SymbolKind::Enum
            | SymbolKind::TypeAlias
            | SymbolKind::Module
    )
}

fn extract_symbol(
    language: Language,
    node: Node<'_>,
    kind: SymbolKind,
    source: &str,
    file: &str,
    parent: Option<&Parent>,
    forced_name: Option<String>,
) -> Option<Symbol> {
    let is_forced = forced_name.is_some();
    let (name, explicit_parent) = forced_name
        .map(|name| (name, None))
        .or_else(|| declaration_name(language, node, source))?;
    let parent_name = explicit_parent
        .as_deref()
        .or_else(|| parent.map(|p| p.name.as_str()));
    let qualified_name = qualify(parent_name, &name);
    let body = node.child_by_field_name("body");
    let params = param_info(language, node, source, body);
    let mut signature_tokens = collect_header_tokens(node, source, body, &params.ranges);
    let mut signature_text = header_text(language, node, source);
    if is_forced {
        signature_tokens = vec![
            Token::new("keyword", kind.as_str(), false),
            Token::new("identifier", name.clone(), true),
        ];
        signature_text = format!("{} {}", kind.as_str(), name);
    }
    let mut body_tokens = if matches!(kind, SymbolKind::Function | SymbolKind::Method) {
        match body {
            Some(body) => collect_body_tokens(body, source, &params.names),
            None => signature_body_fingerprint(&signature_tokens, &name),
        }
    } else if kind == SymbolKind::Field {
        signature_body_fingerprint(&signature_tokens, &name)
    } else {
        body.map(|n| collect_type_body_tokens(language, n, source))
            .unwrap_or_else(|| {
                vec![
                    Token::new("type", kind.as_str(), false),
                    Token::new("empty", "", false),
                ]
            })
    };
    if language == Language::Bash {
        while body_tokens.len() < 6 {
            body_tokens.push(Token::new("body", "bash", false));
        }
    }
    Some(make_symbol(SymbolParts {
        kind,
        name: name.clone(),
        qualified_name,
        parent: parent_name.map(str::to_string),
        file: file.to_string(),
        range: range(node),
        signature_text,
        signature_tokens,
        body_tokens,
        is_public: is_public(language, node, source),
    }))
}

fn declaration_name(
    language: Language,
    node: Node<'_>,
    source: &str,
) -> Option<(String, Option<String>)> {
    if language == Language::Swift {
        return match node.kind() {
            "init_declaration" => Some(("init".to_string(), None)),
            "subscript_declaration" => Some(("subscript".to_string(), None)),
            "typealias_declaration" => {
                field_text(node, "name", source).map(|name| (name.to_string(), None))
            }
            _ => field_text(node, "name", source).map(split_qualified),
        };
    }
    if language == Language::Zig {
        return field_text(node, "name", source).map(|name| (name.to_string(), None));
    }
    if matches!(language, Language::C | Language::Cpp)
        && matches!(
            node.kind(),
            "function_definition" | "field_declaration" | "declaration"
        )
    {
        let declarator = node.child_by_field_name("declarator")?;
        let text = declarator_text(declarator, source)?;
        return Some(split_qualified(&text));
    }
    if language == Language::Java && node.kind() == "field_declaration" {
        let declarator = node.child_by_field_name("declarator")?;
        return Some((declarator_text(declarator, source)?, None));
    }
    if language == Language::CSharp && node.kind() == "field_declaration" {
        let name = find_descendant(node, "variable_declarator", source)?;
        return Some((name, None));
    }
    if language == Language::Php && node.kind() == "property_declaration" {
        let name = find_descendant(node, "property_element", source)?;
        return Some((name.trim_start_matches('$').to_string(), None));
    }
    field_text(node, "name", source).map(split_qualified)
}

fn split_qualified(value: &str) -> (String, Option<String>) {
    let value = value.trim();
    if let Some((prefix, name)) = value.rsplit_once("::") {
        if !name.is_empty() {
            return (name.to_string(), Some(prefix.replace("::", ".")));
        }
    }
    (value.to_string(), None)
}

fn declarator_text(node: Node<'_>, source: &str) -> Option<String> {
    if matches!(
        node.kind(),
        "identifier"
            | "field_identifier"
            | "type_identifier"
            | "namespace_identifier"
            | "operator_name"
            | "destructor_name"
            | "qualified_identifier"
    ) {
        return Some(node_text(node, source));
    }
    if let Some(name) = node.child_by_field_name("name") {
        return Some(node_text(name, source));
    }
    if let Some(declarator) = node.child_by_field_name("declarator") {
        if let Some(name) = declarator_text(declarator, source) {
            return Some(name);
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if let Some(name) = declarator_text(child, source) {
            return Some(name);
        }
    }
    None
}

fn find_descendant(node: Node<'_>, kind: &str, source: &str) -> Option<String> {
    if node.kind() == kind {
        if let Some(name) = node.child_by_field_name("name") {
            let text = node_text(name, source);
            if !text.is_empty() {
                return Some(text);
            }
        }
        if let Ok(text) = node.utf8_text(source.as_bytes()) {
            let text = text.trim();
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if let Some(found) = find_descendant(child, kind, source) {
            return Some(found);
        }
    }
    None
}

fn is_cpp_method(node: Node<'_>) -> bool {
    let Some(declarator) = node.child_by_field_name("declarator") else {
        return false;
    };
    contains_kind(declarator, "function_declarator")
}

fn contains_kind(node: Node<'_>, kind: &str) -> bool {
    if node.kind() == kind {
        return true;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if contains_kind(child, kind) {
            return true;
        }
    }
    false
}

fn insert_ranges(node: Node<'_>, ranges: &mut HashSet<(usize, usize)>) {
    ranges.insert((node.start_byte(), node.end_byte()));
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        insert_ranges(child, ranges);
    }
}

struct ParamInfo {
    ranges: HashSet<(usize, usize)>,
    names: HashMap<String, String>,
}

fn param_info(
    language: Language,
    node: Node<'_>,
    source: &str,
    body: Option<Node<'_>>,
) -> ParamInfo {
    let mut info = ParamInfo {
        ranges: HashSet::new(),
        names: HashMap::new(),
    };
    if matches!(language, Language::Swift | Language::Ruby | Language::Bash) {
        return info;
    }
    collect_param_info(node, source, body, &mut info);
    info
}

fn collect_param_info(node: Node<'_>, source: &str, body: Option<Node<'_>>, info: &mut ParamInfo) {
    if let Some(body) = body {
        if node.start_byte() == body.start_byte() && node.end_byte() == body.end_byte() {
            return;
        }
    }
    if !is_comment(node.kind()) {
        let is_param = matches!(
            node.kind(),
            "parameter"
                | "parameter_declaration"
                | "optional_parameter_declaration"
                | "variadic_parameter_declaration"
                | "formal_parameter"
                | "simple_parameter"
                | "property_promotion_parameter"
        );
        if is_param {
            let name = node
                .child_by_field_name("name")
                .or_else(|| {
                    node.child_by_field_name("pattern")
                        .filter(|pattern| pattern.kind() == "identifier")
                })
                .or_else(|| {
                    node.child_by_field_name("declarator")
                        .and_then(last_identifier)
                });
            if let Some(name) = name {
                let text = node_text(name, source);
                if !text.is_empty() {
                    let next = info.names.len();
                    let placeholder = info
                        .names
                        .entry(text.clone())
                        .or_insert_with(|| format!("$p{next}"))
                        .clone();
                    if let Some(stripped) = text.strip_prefix('$') {
                        info.names
                            .entry(stripped.to_string())
                            .or_insert(placeholder);
                    }
                    insert_ranges(name, &mut info.ranges);
                }
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_param_info(child, source, body, info);
    }
}

fn last_identifier(node: Node<'_>) -> Option<Node<'_>> {
    let mut found = None;
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if let Some(id) = last_identifier(child) {
            found = Some(id);
        }
    }
    if found.is_none() && node.kind().contains("identifier") {
        found = Some(node);
    }
    found
}

fn signature_body_fingerprint(signature_tokens: &[Token], name: &str) -> Vec<Token> {
    let qualified_suffix = format!("::{name}");
    let mut tokens: Vec<Token> = signature_tokens
        .iter()
        .filter(|token| {
            let text = token.text.as_ref();
            text != name && !text.ends_with(&qualified_suffix)
        })
        .cloned()
        .collect();
    while tokens.len() < 6 {
        tokens.push(Token::new("body", "abstract", false));
    }
    tokens
}

fn collect_body_tokens(
    body: Node<'_>,
    source: &str,
    params: &HashMap<String, String>,
) -> Vec<Token> {
    let mut out = Vec::new();
    collect_body_into(body, source, params, &mut out);
    out
}

fn collect_body_into(
    node: Node<'_>,
    source: &str,
    params: &HashMap<String, String>,
    out: &mut Vec<Token>,
) {
    if is_comment(node.kind()) {
        return;
    }
    if node.child_count() == 0 {
        if let Ok(text) = node.utf8_text(source.as_bytes()) {
            let text = text.trim();
            if !text.is_empty() {
                let text = if is_ident_kind(node.kind()) && !is_member_name(node) {
                    params
                        .get(text)
                        .cloned()
                        .unwrap_or_else(|| text.to_string())
                } else {
                    text.to_string()
                };
                out.push(Token::new(node.kind(), text, is_ident_kind(node.kind())));
            }
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_body_into(child, source, params, out);
    }
}

fn is_member_name(node: Node<'_>) -> bool {
    node.parent()
        .map(|parent| {
            matches!(
                parent.kind(),
                "field_expression"
                    | "member_access_expression"
                    | "field_access"
                    | "navigation_expression"
                    | "scoped_identifier"
                    | "qualified_identifier"
            )
        })
        .unwrap_or(false)
}

fn collect_type_body_tokens(language: Language, body: Node<'_>, source: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        if classify(language, child, source, true).is_some() {
            continue;
        }
        out.extend(collect_tokens(child, source, &TokenOptions::NONE));
    }
    if out.is_empty() {
        out.push(Token::new("type", "empty", false));
        out.push(Token::new("type", "body", false));
    }
    out
}

fn collect_header_tokens(
    node: Node<'_>,
    source: &str,
    body: Option<Node<'_>>,
    params: &HashSet<(usize, usize)>,
) -> Vec<Token> {
    let mut out = Vec::new();
    collect_header_into(node, source, body, params, &mut out);
    strip_trailing_commas(&mut out);
    out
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

fn collect_header_into(
    node: Node<'_>,
    source: &str,
    body: Option<Node<'_>>,
    params: &HashSet<(usize, usize)>,
    out: &mut Vec<Token>,
) {
    if let Some(body) = body {
        if node.start_byte() == body.start_byte() && node.end_byte() == body.end_byte() {
            return;
        }
    }
    if is_comment(node.kind()) {
        return;
    }
    if node.child_count() == 0 {
        if let Ok(text) = node.utf8_text(source.as_bytes()) {
            let text = text.trim();
            if !text.is_empty() {
                let text = if params.contains(&(node.start_byte(), node.end_byte())) {
                    "$param".to_string()
                } else {
                    text.to_string()
                };
                out.push(Token::new(node.kind(), text, is_ident_kind(node.kind())));
            }
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_header_into(child, source, body, params, out);
    }
}

fn is_comment(kind: &str) -> bool {
    matches!(
        kind,
        "comment" | "line_comment" | "block_comment" | "doc_comment"
    )
}

fn is_ident_kind(kind: &str) -> bool {
    kind.contains("identifier") || matches!(kind, "name" | "variable_name" | "word" | "constant")
}

fn header_text(language: Language, node: Node<'_>, source: &str) -> String {
    let text = node_text(node, source);
    let header = if language == Language::Ruby {
        text.lines().next().unwrap_or(&text).trim()
    } else {
        text.split('{').next().unwrap_or(&text).trim()
    };
    header.trim_end_matches(';').trim().to_string()
}

fn qualify(parent: Option<&str>, name: &str) -> String {
    match parent {
        Some(parent) if !parent.is_empty() => format!("{parent}.{name}"),
        _ => name.to_string(),
    }
}

fn is_public(language: Language, node: Node<'_>, source: &str) -> bool {
    let header = header_text(language, node, source);
    match language {
        Language::Rust => header.contains("pub"),
        Language::Java | Language::CSharp => header.contains("public "),
        Language::Swift => header.contains("public ") || header.contains("open "),
        Language::Php => !header.contains("private ") && !header.contains("protected "),
        Language::C | Language::Cpp => !header.contains("static "),
        Language::Zig => header.contains("pub "),
        Language::Ruby => {
            !header.trim_start().starts_with("private")
                && !header.trim_start().starts_with("protected")
        }
        Language::Bash => true,
        _ => true,
    }
}

fn zig_container<'a>(node: Node<'a>, source: &str) -> Option<(SymbolKind, String, Node<'a>)> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        let kind = match child.kind() {
            "struct_declaration" => SymbolKind::Struct,
            "enum_declaration" => SymbolKind::Enum,
            "union_declaration" => SymbolKind::Struct,
            "opaque_declaration" => SymbolKind::Struct,
            _ => continue,
        };
        let name = node
            .children(&mut node.walk())
            .find(|child| child.kind() == "identifier")
            .map(|child| node_text(child, source))?;
        return Some((kind, name, child));
    }
    None
}
