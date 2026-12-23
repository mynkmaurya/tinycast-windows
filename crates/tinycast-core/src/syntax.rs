#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxKind {
    Keyword,
    String,
    Number,
    Comment,
    TypeName,
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxToken {
    pub kind: SyntaxKind,
    pub start: usize,
    pub len: usize,
}

const KEYWORDS: &[&str] = &[
    "fn", "let", "mut", "pub", "struct", "enum", "impl", "trait", "for", "while", "loop", "if",
    "else", "match", "return", "use", "mod", "crate", "async", "await", "const", "static",
    "func", "var", "class", "import", "def", "from", "function", "export", "switch", "case",
];

/// Fast single-pass syntax highlighter matching `Packages/SyntaxHighlighting`.
pub fn tokenize_code(source: &str) -> Vec<SyntaxToken> {
    if source.len() > 40_000 {
        return Vec::new();
    }
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            let start = i;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            tokens.push(SyntaxToken {
                kind: SyntaxKind::Comment,
                start,
                len: i - start,
            });
            continue;
        }
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                let done = bytes[i] == quote;
                i += 1;
                if done {
                    break;
                }
            }
            tokens.push(SyntaxToken {
                kind: SyntaxKind::String,
                start,
                len: i - start,
            });
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'.' | b'_'))
            {
                i += 1;
            }
            tokens.push(SyntaxToken {
                kind: SyntaxKind::Number,
                start,
                len: i - start,
            });
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &source[start..i];
            let kind = if KEYWORDS.contains(&word) {
                SyntaxKind::Keyword
            } else if word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                SyntaxKind::TypeName
            } else {
                SyntaxKind::Plain
            };
            if kind != SyntaxKind::Plain {
                tokens.push(SyntaxToken {
                    kind,
                    start,
                    len: i - start,
                });
            }
            continue;
        }
        i += 1;
    }
    tokens
}
