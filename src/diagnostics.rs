//! Compiler diagnostics (errors and warnings) and their rendering with a
//! source excerpt.

use crate::span::Span;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Severity::Error => write!(f, "error"),
            Severity::Warning => write!(f, "warning"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub span: Span,
    /// Optional short code, used by lints (for example `unused`).
    pub code: Option<&'static str>,
    /// Optional suggestion printed after the excerpt.
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn error(message: impl Into<String>, span: Span) -> Self {
        Diagnostic {
            severity: Severity::Error,
            message: message.into(),
            span,
            code: None,
            help: None,
        }
    }

    pub fn warning(code: &'static str, message: impl Into<String>, span: Span) -> Self {
        Diagnostic {
            severity: Severity::Warning,
            message: message.into(),
            span,
            code: Some(code),
            help: None,
        }
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }

    /// Render as a multi-line message with a source excerpt:
    ///
    /// ```text
    /// error: type mismatch: expected int, found bool
    ///  --> prog.0var:3:15
    ///   |
    /// 3 |     int v$0 = true;
    ///   |               ^^^^
    /// ```
    pub fn render(&self, source: &str, path: &str, color: bool) -> String {
        let paint = Painter { color };
        let mut out = String::new();
        let (label, label_color) = match self.severity {
            Severity::Error => ("error", RED),
            Severity::Warning => ("warning", YELLOW),
        };
        let header = match self.code {
            Some(code) => format!("{}[{}]", label, code),
            None => label.to_string(),
        };
        out.push_str(&paint.wrap(&header, label_color, true));
        out.push_str(&paint.wrap(&format!(": {}", self.message), "", true));
        out.push('\n');

        if self.span.is_unknown() {
            out.push_str(&format!(" {} {}\n", paint.wrap("-->", BLUE, true), path));
        } else {
            out.push_str(&format!(
                " {} {}:{}:{}\n",
                paint.wrap("-->", BLUE, true),
                path,
                self.span.line,
                self.span.column
            ));
            if let Some(excerpt) = excerpt(source, self.span) {
                let number = self.span.line.to_string();
                let gutter = " ".repeat(number.len());
                let bar = paint.wrap("|", BLUE, true);
                out.push_str(&format!("{} {}\n", gutter, bar));
                out.push_str(&format!(
                    "{} {} {}\n",
                    paint.wrap(&number, BLUE, true),
                    bar,
                    excerpt.text
                ));
                let carets = format!(
                    "{}{}",
                    " ".repeat(excerpt.caret_offset),
                    "^".repeat(excerpt.caret_len)
                );
                out.push_str(&format!(
                    "{} {} {}\n",
                    gutter,
                    bar,
                    paint.wrap(&carets, label_color, true)
                ));
            }
        }

        if let Some(help) = &self.help {
            out.push_str(&format!(
                "  {} {}\n",
                paint.wrap("= help:", BLUE, true),
                help
            ));
        }
        out
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.span.is_unknown() {
            write!(f, "{}: {}", self.severity, self.message)
        } else {
            write!(f, "{}: {} at {}", self.severity, self.message, self.span)
        }
    }
}

/// Render a list of diagnostics, separated by blank lines.
pub fn render_all(diagnostics: &[Diagnostic], source: &str, path: &str, color: bool) -> String {
    diagnostics
        .iter()
        .map(|d| d.render(source, path, color))
        .collect::<Vec<_>>()
        .join("\n")
}

struct Excerpt {
    text: String,
    caret_offset: usize,
    caret_len: usize,
}

fn excerpt(source: &str, span: Span) -> Option<Excerpt> {
    let start = span.start.min(source.len());
    if !source.is_char_boundary(start) {
        return None;
    }
    // Lines end at '\n', '\r\n' or a lone '\r'.
    let line_start = source[..start].rfind(['\n', '\r']).map_or(0, |i| i + 1);
    let line_end = source[start..]
        .find(['\n', '\r'])
        .map_or(source.len(), |i| start + i);
    let raw_line = &source[line_start..line_end];
    let text = raw_line.trim_end_matches('\r').replace('\t', "    ");

    let before = &source[line_start..start];
    let caret_offset = before.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
    let end = span.end.clamp(start, line_end);
    let caret_len = if source.is_char_boundary(end) {
        source[start..end].chars().count().max(1)
    } else {
        1
    };
    Some(Excerpt {
        text,
        caret_offset,
        caret_len,
    })
}

const RED: &str = "31";
const YELLOW: &str = "33";
const BLUE: &str = "34";

struct Painter {
    color: bool,
}

impl Painter {
    fn wrap(&self, text: &str, color: &str, bold: bool) -> String {
        if !self.color {
            return text.to_string();
        }
        let mut codes = Vec::new();
        if bold {
            codes.push("1");
        }
        if !color.is_empty() {
            codes.push(color);
        }
        format!("\x1b[{}m{}\x1b[0m", codes.join(";"), text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_excerpt_with_carets_under_the_span() {
        let source = "main {\n    int v$0 = true;\n}\n";
        let start = source.find("true").unwrap();
        let span = Span::new(start, start + 4, 2, 15);
        let d = Diagnostic::error("type mismatch: expected int, found bool", span)
            .with_help("use an int literal");
        let text = d.render(source, "prog.0var", false);
        let expected = "error: type mismatch: expected int, found bool\n \
                        --> prog.0var:2:15\n  |\n2 |     int v$0 = true;\n  \
                        |               ^^^^\n  = help: use an int literal\n";
        assert_eq!(text, expected);
    }

    #[test]
    fn counts_columns_in_characters_for_non_ascii_lines() {
        let source = "print(\"café\") x";
        let start = source.find('x').unwrap();
        let span = Span::new(start, start + 1, 1, 15);
        let text = Diagnostic::warning("demo", "here", span).render(source, "p", false);
        assert!(text.starts_with("warning[demo]: here"));
        assert!(text.contains(&format!("| {}^", " ".repeat(14))));
    }

    #[test]
    fn excerpts_work_with_every_line_ending() {
        for source in ["a\nmain {\n", "a\r\nmain {\r\n", "a\rmain {\r"] {
            let start = source.find("main").unwrap();
            let span = Span::new(start, start + 4, 2, 1);
            let text = Diagnostic::error("x", span).render(source, "p", false);
            assert!(text.contains("2 | main {\n"), "{:?}", text);
        }
    }

    #[test]
    fn colored_output_contains_ansi_codes() {
        let d = Diagnostic::error("boom", Span::default());
        assert!(d.render("", "p", true).contains("\x1b["));
        assert_eq!(d.to_string(), "error: boom");
    }
}
