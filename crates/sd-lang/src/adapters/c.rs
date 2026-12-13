//! C adapter over the shared C-like engine.
//!
//! C declarations are mostly C/C++ declarator shapes: file-scope
//! `declaration` nodes are expanded into one symbol per declarator (constants
//! and globals), and the ordinary classification path covers functions,
//! structs/unions, enums and fields.

use sd_core::model::{Container, Language, SymbolKind};
use tree_sitter::Node;

use crate::clike::{
    self, c_family_declaration, contains_kind, declarator_text, named_children, split_qualified,
    ClikeSpec, Extra, Parent, Walker,
};
use crate::common::{field_text, normalized_text};
use crate::{Capabilities, LanguageAdapter, Support};

pub(crate) struct CAdapter;

impl LanguageAdapter for CAdapter {
    fn language(&self) -> Language {
        Language::C
    }

    fn grammar(&self) -> tree_sitter::Language {
        tree_sitter_c::LANGUAGE.into()
    }

    fn parse(&self, path: &str, source: &str) -> sd_core::model::FileUnit {
        clike::parse(&CSpec, path, source)
    }

    fn capabilities(&self) -> Capabilities {
        CAPABILITIES
    }
}

struct CSpec;

impl ClikeSpec for CSpec {
    type State = ();

    fn language(&self) -> Language {
        Language::C
    }

    fn grammar(&self) -> tree_sitter::Language {
        tree_sitter_c::LANGUAGE.into()
    }

    fn classify(&self, node: Node<'_>, _source: &str, parent_is_type: bool) -> Option<SymbolKind> {
        match node.kind() {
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
        }
    }

    fn should_recurse(&self, kind: &str) -> bool {
        matches!(
            kind,
            "linkage_specification"
                | "type_definition"
                | "preproc_if"
                | "preproc_ifdef"
                | "preproc_elif"
                | "preproc_else"
        )
    }

    fn item_override(
        &self,
        walker: &mut Walker<'_, Self>,
        node: Node<'_>,
        parent: Option<&Parent>,
        container: Option<&Container>,
        extra: Extra,
    ) -> bool {
        match node.kind() {
            "declaration" if !parent.map(|parent| parent.is_type).unwrap_or(false) => {
                c_family_declaration(walker, node, parent, container, extra);
                true
            }
            // `typedef unsigned long Id;` introduces a public type alias. Walk
            // the children afterwards so a tagged/anonymous struct or enum
            // inside the typedef is still extracted.
            "type_definition" => {
                walker.extract_classified(node, SymbolKind::TypeAlias, parent, container, extra);
                walker.walk_children(node, parent, container);
                true
            }
            _ => false,
        }
    }

    fn declaration_name(&self, node: Node<'_>, source: &str) -> Option<(String, Option<String>)> {
        if matches!(
            node.kind(),
            "function_definition" | "field_declaration" | "declaration" | "type_definition"
        ) {
            let declarator = node.child_by_field_name("declarator")?;
            let text = declarator_text(declarator, source)?;
            return Some(split_qualified(&text));
        }
        field_text(node, "name", source).map(split_qualified)
    }

    fn attributes(&self, node: Node<'_>, source: &str) -> Vec<String> {
        attribute_texts(node, source)
    }

    fn visibility(&self, _state: &(), _node: Node<'_>, _kind: SymbolKind, header: &str) -> bool {
        !header.contains("static ")
    }
}

/// Standard (`[[...]]`), GNU (`__attribute__((...))`) and alignment attributes.
pub(super) fn attribute_texts(node: Node<'_>, source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for child in named_children(node) {
        match child.kind() {
            "attribute_declaration" | "attribute_specifier" => {
                out.push(normalized_text(child, source));
            }
            "type_qualifier" if contains_kind(child, "alignas_qualifier") => {
                out.push(normalized_text(child, source));
            }
            _ => {}
        }
    }
    out
}

const CAPABILITIES: Capabilities = Capabilities {
    functions: Support::Full,
    methods: Support::NotApplicable,
    classes: Support::Full,
    interfaces: Support::NotApplicable,
    enums: Support::Full,
    // Simple `typedef` aliases are extracted; function-pointer and other
    // complex declarator forms are not.
    type_aliases: Support::Partial,
    constructors: Support::NotApplicable,
    fields: Support::Full,
    // Only `const`/initialized file-scope declarations are extracted;
    // uninitialized non-const globals are skipped.
    constants: Support::Partial,
    modules: Support::NotApplicable,
    macros: Support::None,
    decorators: Support::Full,
    generics: Support::NotApplicable,
    containers: Support::NotApplicable,
};
