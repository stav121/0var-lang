//! Top-level error type.

use crate::{diagnostics::Diagnostic, span::Span};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ZvarError {
    /// The source did not compile. Holds every error found, in source order.
    #[error("{}", summarize(.0))]
    Compile(Vec<Diagnostic>),

    /// The program failed while running.
    #[error("runtime error{}: {message}", location(.function, .span))]
    Runtime {
        message: String,
        /// Function that was executing (`main` or `f$N`), when known.
        function: Option<String>,
        /// Source position of the failing instruction, when known.
        span: Option<Span>,
    },

    /// A bytecode file could not be read or is malformed.
    #[error("invalid bytecode: {0}")]
    Bytecode(String),

    #[error("{0}")]
    Io(String),
}

impl ZvarError {
    pub fn runtime(message: impl Into<String>) -> Self {
        ZvarError::Runtime {
            message: message.into(),
            function: None,
            span: None,
        }
    }

    /// Compile diagnostics, if this is a compile error.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        match self {
            ZvarError::Compile(diags) => diags,
            _ => &[],
        }
    }
}

impl From<std::io::Error> for ZvarError {
    fn from(err: std::io::Error) -> Self {
        ZvarError::Io(err.to_string())
    }
}

fn summarize(diags: &[Diagnostic]) -> String {
    diags
        .iter()
        .map(|d| d.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn location(function: &Option<String>, span: &Option<Span>) -> String {
    match (function, span) {
        (Some(f), Some(s)) if !s.is_unknown() => format!(" in {} at {}", f, s),
        (Some(f), _) => format!(" in {}", f),
        (None, Some(s)) if !s.is_unknown() => format!(" at {}", s),
        _ => String::new(),
    }
}

pub type ZvarResult<T> = Result<T, ZvarError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_error_message_includes_location() {
        let err = ZvarError::Runtime {
            message: "division by zero".into(),
            function: Some("f$1".into()),
            span: Some(Span::new(0, 1, 4, 9)),
        };
        assert_eq!(
            err.to_string(),
            "runtime error in f$1 at 4:9: division by zero"
        );
        assert_eq!(
            ZvarError::runtime("x").to_string(),
            "runtime error: x".to_string()
        );
    }

    #[test]
    fn compile_error_lists_each_diagnostic() {
        let err = ZvarError::Compile(vec![
            Diagnostic::error("first", Span::new(0, 1, 1, 1)),
            Diagnostic::error("second", Span::new(2, 3, 2, 1)),
        ]);
        assert_eq!(err.to_string(), "error: first at 1:1\nerror: second at 2:1");
        assert_eq!(err.diagnostics().len(), 2);
    }
}
