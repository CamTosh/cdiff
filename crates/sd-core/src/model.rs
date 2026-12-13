use serde::{Deserialize, Serialize};

pub type Hash = [u8; 32];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    TypeScript,
    Tsx,
    Python,
    Go,
}

impl Language {
    pub fn as_str(self) -> &'static str {
        match self {
            Language::TypeScript => "typescript",
            Language::Tsx => "tsx",
            Language::Python => "python",
            Language::Go => "go",
        }
    }

    pub fn from_extension(path: &str) -> Option<Self> {
        let path = path.to_ascii_lowercase();
        if path.ends_with(".tsx") {
            Some(Language::Tsx)
        } else if path.ends_with(".ts") || path.ends_with(".mts") || path.ends_with(".cts") {
            Some(Language::TypeScript)
        } else if path.ends_with(".py") || path.ends_with(".pyi") {
            Some(Language::Python)
        } else if path.ends_with(".go") {
            Some(Language::Go)
        } else {
            None
        }
    }
}

impl std::str::FromStr for Language {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "typescript" | "ts" => Ok(Language::TypeScript),
            "tsx" => Ok(Language::Tsx),
            "python" | "py" => Ok(Language::Python),
            "go" | "golang" => Ok(Language::Go),
            other => Err(format!(
                "unsupported language `{other}` (expected typescript, tsx, python or go)"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Function,
    Method,
    Class,
    Interface,
    TypeAlias,
    Struct,
    Enum,
    Const,
    Var,
    Module,
    Field,
}

impl SymbolKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SymbolKind::Function => "function",
            SymbolKind::Method => "method",
            SymbolKind::Class => "class",
            SymbolKind::Interface => "interface",
            SymbolKind::TypeAlias => "type_alias",
            SymbolKind::Struct => "struct",
            SymbolKind::Enum => "enum",
            SymbolKind::Const => "const",
            SymbolKind::Var => "var",
            SymbolKind::Module => "module",
            SymbolKind::Field => "field",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Token {
    pub kind: &'static str,
    pub text: Box<str>,
    pub is_ident: bool,
}

impl Token {
    pub fn new(kind: &'static str, text: impl Into<Box<str>>, is_ident: bool) -> Self {
        Self {
            kind,
            text: text.into(),
            is_ident,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRange {
    pub start_line: u32,
    pub start_column: u32,
    pub end_line: u32,
    pub end_column: u32,
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub id: String,
    pub kind: SymbolKind,
    pub name: String,
    pub qualified_name: String,
    pub parent: Option<String>,
    pub file: String,
    pub range: SourceRange,
    pub signature_text: String,
    pub signature_tokens: Vec<Token>,
    pub body_tokens: Vec<Token>,
    pub signature_hash: Hash,
    pub body_hash: Hash,
    pub identity_hash: Hash,
    pub shingles: Vec<u64>,
    pub is_public: bool,
    pub parse_quality: ParseQuality,
}

impl Symbol {
    pub fn identity_parts(&self) -> (&SymbolKind, &str, &Hash, &Hash) {
        (
            &self.kind,
            self.name.as_str(),
            &self.signature_hash,
            &self.body_hash,
        )
    }

    pub fn loc(&self) -> usize {
        self.body_tokens.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParseQuality {
    Ok,
    Degraded,
}

#[derive(Clone, Debug)]
pub struct FileUnit {
    pub path: String,
    pub language: Language,
    pub source_hash: Hash,
    pub symbols: Vec<Symbol>,
    pub parse_quality: ParseQuality,
    pub warnings: Vec<String>,
}

impl FileUnit {
    pub fn new(
        path: impl Into<String>,
        language: Language,
        source: &str,
        symbols: Vec<Symbol>,
        parse_quality: ParseQuality,
        warnings: Vec<String>,
    ) -> Self {
        Self {
            path: path.into(),
            language,
            source_hash: crate::hash::hash_bytes(source.as_bytes()),
            symbols,
            parse_quality,
            warnings,
        }
    }
}
