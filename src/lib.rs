//! Compiler and runtime for 0var, a language without names.
//!
//! Every entity is a prefix and a number: `v$N` (variable), `c$N`
//! (constant), `f$N` (function). The pipeline is
//!
//! ```text
//! source -> lexer -> parser -> sema (resolve + type check) -> codegen -> vm
//! ```
//!
//! The functions in this module run the whole pipeline:
//!
//! ```
//! let program = zvar_lang::compile("main { print(6 * 7); }").unwrap();
//! let output = zvar_lang::run_program(program, "").unwrap();
//! assert_eq!(output, "42\n");
//! ```

pub mod cli;
pub mod codegen;
pub mod diagnostics;
pub mod error;
pub mod lexer;
pub mod parser;
pub mod repl;
pub mod sema;
pub mod span;
pub mod tools;
pub mod types;
pub mod value;
pub mod vm;

pub use diagnostics::{Diagnostic, Severity};
pub use error::{ZvarError, ZvarResult};
pub use span::Span;
pub use value::Value;

/// Crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Source file extensions accepted by the compiler.
pub const SOURCE_EXTENSIONS: [&str; 2] = ["0var", "zvar"];

/// Parse and analyse source code. Returns the annotated tree and the entity
/// information used by the tools.
pub fn analyze(source: &str) -> ZvarResult<(parser::ast::Program, sema::ProgramInfo)> {
    analyze_with(source, &sema::Options::default())
}

/// Like [`analyze`], with options (used by the REPL).
pub fn analyze_with(
    source: &str,
    options: &sema::Options,
) -> ZvarResult<(parser::ast::Program, sema::ProgramInfo)> {
    let (mut program, errors) = parser::parse(source);
    if !errors.is_empty() {
        return Err(ZvarError::Compile(errors));
    }
    let info = sema::analyze_with(&mut program, options).map_err(ZvarError::Compile)?;
    Ok((program, info))
}

/// Compile source code to bytecode.
pub fn compile(source: &str) -> ZvarResult<codegen::Program> {
    let (program, info) = analyze(source)?;
    Ok(codegen::generate(&program, &info))
}

/// Run a compiled program with the given standard input and return what it
/// printed.
pub fn run_program(program: codegen::Program, input: &str) -> ZvarResult<String> {
    let mut output = Vec::new();
    let mut vm = vm::Vm::new(program);
    vm.run(Vec::new(), &mut input.as_bytes(), &mut output)?;
    Ok(String::from_utf8_lossy(&output).into_owned())
}

/// Compile and run source code with the given standard input and return what
/// it printed.
pub fn run_source(source: &str, input: &str) -> ZvarResult<String> {
    run_program(compile(source)?, input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_a_complete_program() {
        let source = r#"
            /// Factorial
            fn f$0(v$0 int) -> int {
                if (v$0 <= 1) { ret 1; }
                ret v$0 * f$0(v$0 - 1);
            }
            main {
                int v$0 = 1;
                while (v$0 <= 5) {
                    print(f$0(v$0));
                    v$0 += 1;
                }
            }
        "#;
        assert_eq!(run_source(source, "").unwrap(), "1\n2\n6\n24\n120\n");
    }

    #[test]
    fn compile_errors_carry_all_diagnostics() {
        let err = compile("main { int v$0 = true; print(v$7); }").unwrap_err();
        assert_eq!(err.diagnostics().len(), 2);
    }
}
