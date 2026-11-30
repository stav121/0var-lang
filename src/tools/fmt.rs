//! Source formatter (`zvar fmt`).
//!
//! Works on the token stream rather than the AST, so comments and blank lines
//! survive. Rules: four-space indentation, one statement per line, `} else {`
//! on one line, spaces around binary operators and after commas, at most one
//! blank line in a row, one blank line between top-level items. The source
//! must parse; formatting broken code could change its meaning.

use crate::{
    diagnostics::Diagnostic,
    lexer::{self, Token, TokenKind},
    parser,
};

/// Format `source`. Returns the formatted text or the syntax errors.
pub fn format_source(source: &str) -> Result<String, Vec<Diagnostic>> {
    let (tokens, lex_errors) = lexer::tokenize(source);
    if !lex_errors.is_empty() {
        return Err(lex_errors);
    }
    let (_, parse_errors) = parser::parse_tokens(tokens.clone());
    if !parse_errors.is_empty() {
        return Err(parse_errors);
    }
    Ok(Formatter::default().run(&tokens))
}

#[derive(Default)]
struct Formatter {
    out: String,
    indent: usize,
    at_line_start: bool,
    /// Nesting of `(` and `[`; statements never end inside them.
    group_depth: usize,
}

impl Formatter {
    fn newline(&mut self) {
        let trimmed = self.out.trim_end_matches([' ', '\t']).len();
        self.out.truncate(trimmed);
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        self.at_line_start = true;
    }

    fn blank_line(&mut self) {
        self.newline();
        if !self.out.is_empty() && !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
    }

    fn write(&mut self, text: &str, space_before: bool) {
        if self.at_line_start {
            self.out.push_str(&"    ".repeat(self.indent));
            self.at_line_start = false;
        } else if space_before {
            self.out.push(' ');
        }
        self.out.push_str(text);
    }

    fn run(mut self, tokens: &[Token]) -> String {
        let tokens: Vec<&Token> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
        let mut prev: Option<&Token> = None;
        let mut prev_code: Option<&TokenKind> = None;
        let mut prev_code_line = 0;
        let mut after_unary = false;
        let mut i = 0;

        while i < tokens.len() {
            let token = tokens[i];
            let kind = &token.kind;
            let next_code = tokens[i + 1..]
                .iter()
                .map(|t| &t.kind)
                .find(|k| !k.is_comment());

            // Keep one blank line where the source had one or more, except
            // right after `{` or right before `}`.
            if let Some(p) = prev {
                let gap = token.span.line > p.span.line + 1;
                // A comment on the same line as `{` counts as part of it.
                let after_open = p.kind == TokenKind::LBrace
                    || (p.kind.is_comment()
                        && prev_code == Some(&TokenKind::LBrace)
                        && p.span.line == prev_code_line);
                let suppressed = after_open || *kind == TokenKind::RBrace;
                if gap && !suppressed && self.group_depth == 0 {
                    self.blank_line();
                }
            }

            match kind {
                TokenKind::LineComment(_) => {
                    let same_line = prev.is_some_and(|p| p.span.line == token.span.line);
                    if same_line {
                        if self.at_line_start {
                            // Undo the line break (and a blank line after a
                            // top-level `}`) to keep the comment on its line.
                            let trimmed = self.out.trim_end_matches('\n').len();
                            self.out.truncate(trimmed);
                            self.at_line_start = false;
                        }
                        self.write(&kind.source_text(), true);
                        self.newline();
                        let closed_item = prev_code == Some(&TokenKind::RBrace) && self.indent == 0;
                        if closed_item && next_code.is_some() {
                            self.blank_line();
                        }
                    } else {
                        if !self.at_line_start {
                            self.newline();
                        }
                        self.write(&kind.source_text(), false);
                        self.newline();
                    }
                }
                TokenKind::DocComment(_) => {
                    if !self.at_line_start {
                        self.newline();
                    }
                    self.write(&kind.source_text(), false);
                    self.newline();
                }
                TokenKind::LBrace => {
                    let empty = tokens.get(i + 1).map(|t| &t.kind) == Some(&TokenKind::RBrace);
                    if empty {
                        self.write("{}", true);
                        i += 1;
                        let after = tokens[i + 1..]
                            .iter()
                            .map(|t| &t.kind)
                            .find(|k| !k.is_comment());
                        self.after_close_brace(after);
                    } else {
                        self.write("{", true);
                        self.indent += 1;
                        self.newline();
                    }
                }
                TokenKind::RBrace => {
                    self.indent = self.indent.saturating_sub(1);
                    if !self.at_line_start {
                        self.newline();
                    }
                    self.write("}", false);
                    self.after_close_brace(next_code);
                }
                TokenKind::Semicolon => {
                    self.write(";", false);
                    if self.group_depth == 0 {
                        self.newline();
                    }
                }
                _ => {
                    let space = !after_unary && space_before(prev_code, kind);
                    self.write(&kind.source_text(), space);
                }
            }

            after_unary = match kind {
                TokenKind::Bang => true,
                TokenKind::Minus => !prev_code.is_some_and(TokenKind::ends_operand),
                _ => false,
            };
            match kind {
                TokenKind::LParen | TokenKind::LBracket => self.group_depth += 1,
                TokenKind::RParen | TokenKind::RBracket => {
                    self.group_depth = self.group_depth.saturating_sub(1)
                }
                _ => {}
            }
            if !kind.is_comment() {
                prev_code = Some(&tokens[i].kind);
                prev_code_line = tokens[i].span.line;
            }
            prev = Some(tokens[i]);
            i += 1;
        }

        self.newline();
        let trimmed = self.out.trim_end_matches('\n').len();
        self.out.truncate(trimmed);
        if !self.out.is_empty() {
            self.out.push('\n');
        }
        self.out
    }

    /// After `}`: stay on the line for `else`, otherwise end the line, and
    /// separate top-level items with a blank line.
    fn after_close_brace(&mut self, next: Option<&TokenKind>) {
        if next == Some(&TokenKind::Else) {
            return;
        }
        self.newline();
        if self.indent == 0 && next.is_some() {
            self.blank_line();
        }
    }
}

fn space_before(prev: Option<&TokenKind>, current: &TokenKind) -> bool {
    use TokenKind::*;
    let Some(prev) = prev else {
        return false;
    };
    if matches!(current, RParen | RBracket | Comma | Semicolon) {
        return false;
    }
    if matches!(prev, LParen | LBracket) {
        return false;
    }
    match current {
        LParen => !matches!(
            prev,
            Func(_) | Print | Read | Len | Push | Describe | TyInt | TyStr
        ),
        LBracket => !(prev.ends_operand() || matches!(prev, TyInt | TyStr | TyBool)),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(source: &str) -> String {
        format_source(source).expect("formats")
    }

    #[test]
    fn normalises_spacing_and_indentation() {
        let messy = "fn f$0(v$0 int,v$1 int)->int{ret v$0+v$1*2;}\nmain{int[] v$0=[1,2,-3];\nif(v$0[0]>=1&&!false){print(f$0(1,-v$0[1]));}else{print(len(v$0));}}";
        let expected = "\
fn f$0(v$0 int, v$1 int) -> int {
    ret v$0 + v$1 * 2;
}

main {
    int[] v$0 = [1, 2, -3];
    if (v$0[0] >= 1 && !false) {
        print(f$0(1, -v$0[1]));
    } else {
        print(len(v$0));
    }
}
";
        assert_eq!(fmt(messy), expected);
    }

    #[test]
    fn keeps_comments_and_single_blank_lines() {
        let source = "/// Entry\nmain { // start\n\n\n    int v$0 = 1; // one\n    // standalone\n\n    v$0 -= 1;\n}\n";
        let expected = "\
/// Entry
main { // start
    int v$0 = 1; // one
    // standalone

    v$0 -= 1;
}
";
        assert_eq!(fmt(source), expected);
    }

    #[test]
    fn formats_empty_blocks_and_else_if_chains() {
        let source = "fn f$0() {}\nmain { if (true) { } else if (false) {} else { while (true) { break; } } }";
        let expected = "\
fn f$0() {}

main {
    if (true) {} else if (false) {} else {
        while (true) {
            break;
        }
    }
}
";
        assert_eq!(fmt(source), expected);
    }

    #[test]
    fn keeps_comments_after_closing_braces_and_is_stable() {
        let source =
            "fn f$0() {} // x\nmain {\n    if (true) {\n        f$0();\n    } // inner\n} // y\n";
        let expected =
            "fn f$0() {} // x\n\nmain {\n    if (true) {\n        f$0();\n    } // inner\n} // y\n";
        let once = fmt(source);
        assert_eq!(once, expected);
        assert_eq!(fmt(&once), once);
        let with_else = "main { if (true) { } // a\n else { print(1); } }";
        let once = fmt(with_else);
        assert_eq!(fmt(&once), once);
    }

    #[test]
    fn is_idempotent() {
        let source = "main {\n  str v$0 = \"a\\n\\\"b\\\"\";\n  int v$1 = int(str(2)) - -1;\n  v$1 %= 3; print(v$0 + str(v$1));\n}";
        let once = fmt(source);
        assert_eq!(fmt(&once), once);
        assert!(once.contains("\"a\\n\\\"b\\\"\""));
        assert!(once.contains("int(str(2)) - -1"));
    }

    #[test]
    fn refuses_code_that_does_not_parse() {
        assert!(format_source("main { int v$0 = ; }").is_err());
        assert!(format_source("main { @ }").is_err());
    }
}
