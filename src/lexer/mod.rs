//! Lexer: turns source text into tokens with spans.
//!
//! Newlines are plain whitespace. Comments are kept as tokens so that the
//! formatter can reproduce them; [`tokenize`] returns them and the parser
//! drops line comments itself. The lexer reports every error it finds and
//! keeps going, so one stray character does not hide later problems.

pub mod token;

use crate::diagnostics::Diagnostic;
use crate::span::Span;
pub use token::{Token, TokenKind};

/// Tokenize `source`. Returns all tokens (ending with `Eof`) and any errors.
pub fn tokenize(source: &str) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut lexer = Lexer::new(source);
    let mut tokens = Vec::new();
    loop {
        let token = lexer.next_token();
        let done = token.kind == TokenKind::Eof;
        tokens.push(token);
        if done {
            break;
        }
    }
    (tokens, lexer.errors)
}

struct Lexer<'a> {
    source: &'a str,
    /// Byte offset of the next unread character.
    pos: usize,
    line: u32,
    column: u32,
    errors: Vec<Diagnostic>,
}

/// Start of a token: byte offset, line and column.
#[derive(Clone, Copy)]
struct Mark {
    pos: usize,
    line: u32,
    column: u32,
}

impl<'a> Lexer<'a> {
    fn new(source: &'a str) -> Self {
        // Skip a UTF-8 byte order mark, which some editors write.
        let pos = if source.starts_with('\u{feff}') { 3 } else { 0 };
        Lexer {
            source,
            pos,
            line: 1,
            column: 1,
            errors: Vec::new(),
        }
    }

    fn peek(&self) -> Option<char> {
        self.source[self.pos..].chars().next()
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.source[self.pos..].chars().nth(n)
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        // A lone '\r' (old Mac line ending) also ends a line.
        let lone_cr = ch == '\r' && self.peek() != Some('\n');
        if ch == '\n' || lone_cr {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(ch)
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn mark(&self) -> Mark {
        Mark {
            pos: self.pos,
            line: self.line,
            column: self.column,
        }
    }

    fn span_from(&self, mark: Mark) -> Span {
        Span::new(mark.pos, self.pos, mark.line, mark.column)
    }

    fn token(&self, kind: TokenKind, mark: Mark) -> Token {
        Token::new(kind, self.span_from(mark))
    }

    fn error(&mut self, message: impl Into<String>, span: Span) {
        self.errors.push(Diagnostic::error(message, span));
    }

    fn next_token(&mut self) -> Token {
        loop {
            while self.peek().is_some_and(char::is_whitespace) {
                self.bump();
            }
            let mark = self.mark();
            let Some(ch) = self.bump() else {
                return self.token(TokenKind::Eof, mark);
            };

            let kind = match ch {
                '0'..='9' => self.number(mark),
                '"' => self.string(mark),
                c if c.is_alphabetic() || c == '_' => self.word(mark),
                '/' if self.peek() == Some('/') => self.comment(),
                '+' => self.with_assign(TokenKind::Plus, TokenKind::PlusAssign),
                '-' if self.eat('>') => Some(TokenKind::Arrow),
                '-' => self.with_assign(TokenKind::Minus, TokenKind::MinusAssign),
                '*' => self.with_assign(TokenKind::Star, TokenKind::StarAssign),
                '/' => self.with_assign(TokenKind::Slash, TokenKind::SlashAssign),
                '%' => self.with_assign(TokenKind::Percent, TokenKind::PercentAssign),
                '=' => self.with_assign(TokenKind::Assign, TokenKind::EqEq),
                '!' => self.with_assign(TokenKind::Bang, TokenKind::NotEq),
                '<' => self.with_assign(TokenKind::Lt, TokenKind::LtEq),
                '>' => self.with_assign(TokenKind::Gt, TokenKind::GtEq),
                '&' if self.eat('&') => Some(TokenKind::AndAnd),
                '|' if self.eat('|') => Some(TokenKind::OrOr),
                '(' => Some(TokenKind::LParen),
                ')' => Some(TokenKind::RParen),
                '{' => Some(TokenKind::LBrace),
                '}' => Some(TokenKind::RBrace),
                '[' => Some(TokenKind::LBracket),
                ']' => Some(TokenKind::RBracket),
                ';' => Some(TokenKind::Semicolon),
                ',' => Some(TokenKind::Comma),
                '&' | '|' => {
                    let span = self.span_from(mark);
                    self.errors.push(
                        Diagnostic::error(format!("unexpected character '{}'", ch), span)
                            .with_help(format!("did you mean '{}{}'?", ch, ch)),
                    );
                    None
                }
                other => {
                    let span = self.span_from(mark);
                    self.error(format!("unexpected character '{}'", other), span);
                    None
                }
            };

            if let Some(kind) = kind {
                return self.token(kind, mark);
            }
            // On error, skip the bad input and try the next token.
        }
    }

    /// `op` alone, or `op_eq` if followed by `=`.
    fn with_assign(&mut self, op: TokenKind, op_eq: TokenKind) -> Option<TokenKind> {
        if self.eat('=') {
            Some(op_eq)
        } else {
            Some(op)
        }
    }

    fn number(&mut self, mark: Mark) -> Option<TokenKind> {
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.bump();
        }
        if self.peek().is_some_and(|c| c.is_alphabetic() || c == '_') {
            while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                self.bump();
            }
            let span = self.span_from(mark);
            let text = &self.source[mark.pos..self.pos];
            self.error(format!("invalid number '{}'", text), span);
            return None;
        }
        let text = &self.source[mark.pos..self.pos];
        match text.parse::<i64>() {
            Ok(n) => Some(TokenKind::Int(n)),
            Err(_) => {
                let span = self.span_from(mark);
                let message = format!(
                    "integer literal {} does not fit in a 64-bit int (max {})",
                    text,
                    i64::MAX
                );
                self.error(message, span);
                None
            }
        }
    }

    fn string(&mut self, mark: Mark) -> Option<TokenKind> {
        let mut value = String::new();
        let mut ok = true;
        loop {
            match self.peek() {
                None | Some('\n') => {
                    let span = self.span_from(mark);
                    self.errors.push(
                        Diagnostic::error("unterminated string literal", span)
                            .with_help("close the string with \" on the same line"),
                    );
                    return None;
                }
                Some('"') => {
                    self.bump();
                    break;
                }
                Some('\\') => {
                    let escape_mark = self.mark();
                    self.bump();
                    match self.bump() {
                        Some('n') => value.push('\n'),
                        Some('t') => value.push('\t'),
                        Some('r') => value.push('\r'),
                        Some('0') => value.push('\0'),
                        Some('\\') => value.push('\\'),
                        Some('"') => value.push('"'),
                        Some(other) if other != '\n' => {
                            let span = self.span_from(escape_mark);
                            self.errors.push(
                                Diagnostic::error(
                                    format!("unknown escape sequence '\\{}'", other),
                                    span,
                                )
                                .with_help("supported escapes: \\n \\t \\r \\0 \\\\ \\\""),
                            );
                            ok = false;
                        }
                        _ => {
                            let span = self.span_from(mark);
                            self.error("unterminated string literal", span);
                            return None;
                        }
                    }
                }
                Some(c) => {
                    self.bump();
                    value.push(c);
                }
            }
        }
        ok.then_some(TokenKind::Str(value))
    }

    fn word(&mut self, mark: Mark) -> Option<TokenKind> {
        while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_') {
            self.bump();
        }
        let word = &self.source[mark.pos..self.pos];

        if self.peek() == Some('$') {
            return self.entity(mark, word);
        }
        if let Some(keyword) = TokenKind::keyword(word) {
            return Some(keyword);
        }

        let span = self.span_from(mark);
        let message = format!("unknown word '{}'", word);
        self.errors.push(Diagnostic::error(message, span).with_help(
            "0var has no names: use v$N for variables, c$N for constants and f$N for functions",
        ));
        None
    }

    fn entity(&mut self, mark: Mark, prefix: &str) -> Option<TokenKind> {
        let prefix = prefix.to_string();
        self.bump(); // '$'
        let digits_start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.bump();
        }
        // Consume trailing identifier characters so the error covers them.
        let mut trailing = false;
        while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_') {
            self.bump();
            trailing = true;
        }
        let span = self.span_from(mark);
        let digits = &self.source[digits_start..self.pos];
        let text = &self.source[mark.pos..self.pos];

        let make: fn(u32) -> TokenKind = match prefix.as_str() {
            "v" => TokenKind::Var,
            "c" => TokenKind::Const,
            "f" => TokenKind::Func,
            _ => {
                self.errors.push(
                    Diagnostic::error(format!("unknown entity prefix in '{}'", text), span)
                        .with_help(
                            "entities start with v$ (variable), c$ (constant) or f$ (function)",
                        ),
                );
                return None;
            }
        };
        if digits.is_empty() || trailing {
            self.errors.push(
                Diagnostic::error(format!("invalid entity '{}'", text), span).with_help(format!(
                    "write a number after the $, for example {}$0",
                    prefix
                )),
            );
            return None;
        }
        if digits.len() > 1 && digits.starts_with('0') {
            self.error(
                format!("entity number in '{}' must not have leading zeros", text),
                span,
            );
            return None;
        }
        match digits.parse::<u32>() {
            Ok(n) => Some(make(n)),
            Err(_) => {
                self.error(
                    format!(
                        "entity number in '{}' is too large (max {})",
                        text,
                        u32::MAX
                    ),
                    span,
                );
                None
            }
        }
    }

    /// Called after the first `/` when the next character is also `/`.
    fn comment(&mut self) -> Option<TokenKind> {
        self.bump(); // second '/'
        let is_doc = self.peek() == Some('/') && self.peek_at(1) != Some('/');
        if is_doc {
            self.bump(); // third '/'
        }
        let start = self.pos;
        while self.peek().is_some_and(|c| c != '\n') {
            self.bump();
        }
        let text = self.source[start..self.pos].trim_end_matches('\r');
        if is_doc {
            Some(TokenKind::DocComment(text.trim().to_string()))
        } else {
            Some(TokenKind::LineComment(text.trim_end().to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> Vec<TokenKind> {
        let (tokens, errors) = tokenize(source);
        assert!(errors.is_empty(), "unexpected errors: {:?}", errors);
        tokens.into_iter().map(|t| t.kind).collect()
    }

    fn errors(source: &str) -> Vec<String> {
        tokenize(source).1.into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn lexes_operators_including_compound_assignment() {
        use TokenKind::*;
        assert_eq!(
            kinds("+ += - -= -> * *= / /= % %= = == ! != < <= > >= && ||"),
            vec![
                Plus,
                PlusAssign,
                Minus,
                MinusAssign,
                Arrow,
                Star,
                StarAssign,
                Slash,
                SlashAssign,
                Percent,
                PercentAssign,
                Assign,
                EqEq,
                Bang,
                NotEq,
                Lt,
                LtEq,
                Gt,
                GtEq,
                AndAnd,
                OrOr,
                Eof
            ]
        );
    }

    #[test]
    fn lexes_entities_keywords_and_delimiters() {
        use TokenKind::*;
        assert_eq!(
            kinds("fn f$2(v$0 int[]) { ret c$10; }"),
            vec![
                Fn,
                Func(2),
                LParen,
                Var(0),
                TyInt,
                LBracket,
                RBracket,
                RParen,
                LBrace,
                Ret,
                Const(10),
                Semicolon,
                RBrace,
                Eof
            ]
        );
        assert_eq!(
            kinds("while break continue read len push str bool"),
            vec![While, Break, Continue, Read, Len, Push, TyStr, TyBool, Eof]
        );
    }

    #[test]
    fn newlines_are_whitespace() {
        assert_eq!(
            kinds("1\n+\n2"),
            vec![
                TokenKind::Int(1),
                TokenKind::Plus,
                TokenKind::Int(2),
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn decodes_string_escapes() {
        assert_eq!(
            kinds(r#""a\nb\t\"q\"\\""#)[0],
            TokenKind::Str("a\nb\t\"q\"\\".into())
        );
    }

    #[test]
    fn handles_non_ascii_text_and_tracks_columns_in_characters() {
        let (tokens, errors) = tokenize("\"café\" v$1");
        assert!(errors.is_empty());
        assert_eq!(tokens[0].kind, TokenKind::Str("café".into()));
        assert_eq!(tokens[1].span.column, 8);
        assert_eq!(
            &"\"café\" v$1"[tokens[1].span.start..tokens[1].span.end],
            "v$1"
        );
    }

    #[test]
    fn records_line_and_column_of_each_token() {
        let (tokens, _) = tokenize("main {\n    print(1);\n}");
        let print = &tokens[2];
        assert_eq!(print.kind, TokenKind::Print);
        assert_eq!((print.span.line, print.span.column), (2, 5));
    }

    #[test]
    fn doc_comments_keep_all_text_and_line_comments_are_tokens() {
        assert_eq!(
            kinds("///Hello\n/// spaced  \n// plain\n//// four"),
            vec![
                TokenKind::DocComment("Hello".into()),
                TokenKind::DocComment("spaced".into()),
                TokenKind::LineComment(" plain".into()),
                TokenKind::LineComment("// four".into()),
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn reports_bad_input_and_continues() {
        let (tokens, errs) = tokenize("name @ v$ v$01 x$1 & 99999999999999999999 v$1");
        assert_eq!(errs.len(), 7, "{:?}", errs);
        assert_eq!(tokens[0].kind, TokenKind::Var(1));
        assert!(errs[0].message.contains("unknown word 'name'"));
        assert!(errs[0].help.as_deref().unwrap().contains("no names"));
    }

    #[test]
    fn reports_string_errors() {
        assert_eq!(errors("\"abc"), vec!["unterminated string literal"]);
        assert_eq!(errors("\"a\\qb\""), vec!["unknown escape sequence '\\q'"]);
        assert_eq!(
            errors("\"ab\ncd\""),
            vec![
                "unterminated string literal",
                "unknown word 'cd'",
                "unterminated string literal"
            ]
        );
    }

    #[test]
    fn accepts_byte_order_mark_and_counts_all_line_endings() {
        let (tokens, errors) = tokenize("\u{feff}main\r\nv$0\rv$1\nv$2");
        assert!(errors.is_empty());
        assert_eq!(tokens[0].kind, TokenKind::Main);
        let lines: Vec<u32> = tokens.iter().map(|t| t.span.line).collect();
        assert_eq!(lines, vec![1, 2, 3, 4, 4]);
    }

    #[test]
    fn rejects_numbers_glued_to_letters() {
        assert_eq!(errors("12ab"), vec!["invalid number '12ab'"]);
    }
}
