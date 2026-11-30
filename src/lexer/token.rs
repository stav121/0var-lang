//! Tokens produced by the lexer.

use crate::span::Span;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    // Literals
    Int(i64),
    Str(String),

    // Entities
    Var(u32),
    Const(u32),
    Func(u32),

    // Keywords
    Fn,
    Main,
    Ret,
    If,
    Else,
    While,
    Break,
    Continue,
    True,
    False,
    TyInt,
    TyStr,
    TyBool,
    Describe,
    Print,
    Read,
    Len,
    Push,

    // Operators
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Assign,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,
    PercentAssign,
    EqEq,
    NotEq,
    Lt,
    Gt,
    LtEq,
    GtEq,
    AndAnd,
    OrOr,
    Bang,

    // Delimiters
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Semicolon,
    Comma,
    Arrow,

    // Comments. The parser ignores `LineComment`; the formatter keeps both.
    /// `/// text`: documentation for the next declaration. Holds the text
    /// after the slashes with leading whitespace removed.
    DocComment(String),
    /// `// text`: holds the text after the slashes, unchanged.
    LineComment(String),

    Eof,
}

impl TokenKind {
    /// Keyword for an identifier, if it is one.
    pub fn keyword(word: &str) -> Option<TokenKind> {
        Some(match word {
            "fn" => TokenKind::Fn,
            "main" => TokenKind::Main,
            "ret" => TokenKind::Ret,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "int" => TokenKind::TyInt,
            "str" => TokenKind::TyStr,
            "bool" => TokenKind::TyBool,
            "describe" => TokenKind::Describe,
            "print" => TokenKind::Print,
            "read" => TokenKind::Read,
            "len" => TokenKind::Len,
            "push" => TokenKind::Push,
            _ => return None,
        })
    }

    pub fn is_comment(&self) -> bool {
        matches!(self, TokenKind::DocComment(_) | TokenKind::LineComment(_))
    }

    /// Tokens that can end an operand. Used to tell a binary `-` from a
    /// unary one when formatting.
    pub fn ends_operand(&self) -> bool {
        matches!(
            self,
            TokenKind::Int(_)
                | TokenKind::Str(_)
                | TokenKind::Var(_)
                | TokenKind::Const(_)
                | TokenKind::True
                | TokenKind::False
                | TokenKind::RParen
                | TokenKind::RBracket
        )
    }

    /// Source text of the token, as the formatter writes it.
    pub fn source_text(&self) -> String {
        match self {
            TokenKind::Int(n) => n.to_string(),
            TokenKind::Str(s) => format!("\"{}\"", crate::value::escape(s)),
            TokenKind::DocComment(s) if s.is_empty() => "///".to_string(),
            TokenKind::DocComment(s) => format!("/// {}", s),
            TokenKind::LineComment(s) => format!("//{}", s),
            other => other.to_string(),
        }
    }
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            TokenKind::Int(n) => return write!(f, "{}", n),
            TokenKind::Str(s) => return write!(f, "\"{}\"", crate::value::escape(s)),
            TokenKind::Var(n) => return write!(f, "v${}", n),
            TokenKind::Const(n) => return write!(f, "c${}", n),
            TokenKind::Func(n) => return write!(f, "f${}", n),
            TokenKind::DocComment(_) => "doc comment",
            TokenKind::LineComment(_) => "comment",
            TokenKind::Fn => "fn",
            TokenKind::Main => "main",
            TokenKind::Ret => "ret",
            TokenKind::If => "if",
            TokenKind::Else => "else",
            TokenKind::While => "while",
            TokenKind::Break => "break",
            TokenKind::Continue => "continue",
            TokenKind::True => "true",
            TokenKind::False => "false",
            TokenKind::TyInt => "int",
            TokenKind::TyStr => "str",
            TokenKind::TyBool => "bool",
            TokenKind::Describe => "describe",
            TokenKind::Print => "print",
            TokenKind::Read => "read",
            TokenKind::Len => "len",
            TokenKind::Push => "push",
            TokenKind::Plus => "+",
            TokenKind::Minus => "-",
            TokenKind::Star => "*",
            TokenKind::Slash => "/",
            TokenKind::Percent => "%",
            TokenKind::Assign => "=",
            TokenKind::PlusAssign => "+=",
            TokenKind::MinusAssign => "-=",
            TokenKind::StarAssign => "*=",
            TokenKind::SlashAssign => "/=",
            TokenKind::PercentAssign => "%=",
            TokenKind::EqEq => "==",
            TokenKind::NotEq => "!=",
            TokenKind::Lt => "<",
            TokenKind::Gt => ">",
            TokenKind::LtEq => "<=",
            TokenKind::GtEq => ">=",
            TokenKind::AndAnd => "&&",
            TokenKind::OrOr => "||",
            TokenKind::Bang => "!",
            TokenKind::LParen => "(",
            TokenKind::RParen => ")",
            TokenKind::LBrace => "{",
            TokenKind::RBrace => "}",
            TokenKind::LBracket => "[",
            TokenKind::RBracket => "]",
            TokenKind::Semicolon => ";",
            TokenKind::Comma => ",",
            TokenKind::Arrow => "->",
            TokenKind::Eof => "end of file",
        };
        f.write_str(text)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub fn new(kind: TokenKind, span: Span) -> Self {
        Token { kind, span }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_entities_and_symbols() {
        assert_eq!(TokenKind::Var(0).to_string(), "v$0");
        assert_eq!(TokenKind::Const(1).to_string(), "c$1");
        assert_eq!(TokenKind::Func(2).to_string(), "f$2");
        assert_eq!(TokenKind::PercentAssign.to_string(), "%=");
        assert_eq!(TokenKind::Str("a\nb".into()).to_string(), "\"a\\nb\"");
        assert_eq!(TokenKind::Eof.to_string(), "end of file");
    }

    #[test]
    fn recognises_keywords() {
        assert_eq!(TokenKind::keyword("while"), Some(TokenKind::While));
        assert_eq!(TokenKind::keyword("int"), Some(TokenKind::TyInt));
        assert_eq!(TokenKind::keyword("name"), None);
    }

    #[test]
    fn source_text_round_trips_comments() {
        assert_eq!(TokenKind::DocComment("Hi".into()).source_text(), "/// Hi");
        assert_eq!(TokenKind::DocComment(String::new()).source_text(), "///");
        assert_eq!(TokenKind::LineComment(" x".into()).source_text(), "// x");
    }
}
