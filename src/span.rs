//! Source locations.
//!
//! A [`Span`] records both byte offsets (for slicing and source rewriting)
//! and the 1-based line and column of its start (for messages). Columns count
//! characters, not bytes, so they match what an editor shows.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Span {
    /// Byte offset of the first character.
    pub start: usize,
    /// Byte offset one past the last character.
    pub end: usize,
    /// 1-based line of `start`.
    pub line: u32,
    /// 1-based column of `start`, counted in characters.
    pub column: u32,
}

impl Span {
    pub fn new(start: usize, end: usize, line: u32, column: u32) -> Self {
        Span {
            start,
            end,
            line,
            column,
        }
    }

    /// Span covering `self` through `other`. The position stays at `self`.
    pub fn to(self, other: Span) -> Span {
        Span {
            start: self.start,
            end: other.end.max(self.end),
            line: self.line,
            column: self.column,
        }
    }

    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// True for spans that do not point into real source (line 0).
    pub fn is_unknown(&self) -> bool {
        self.line == 0
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.line, self.column)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_spans_keeping_start_position() {
        let a = Span::new(4, 7, 2, 5);
        let b = Span::new(10, 12, 2, 11);
        let joined = a.to(b);
        assert_eq!(joined, Span::new(4, 12, 2, 5));
        assert_eq!(joined.len(), 8);
    }

    #[test]
    fn displays_line_and_column() {
        assert_eq!(Span::new(0, 1, 3, 9).to_string(), "3:9");
        assert!(Span::default().is_unknown());
        assert!(Span::default().is_empty());
    }
}
