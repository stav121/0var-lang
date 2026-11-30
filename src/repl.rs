//! Interactive REPL.
//!
//! A [`Session`] keeps variables, constants and functions between inputs.
//! Each input is compiled as the body of `main`, with the session's entities
//! declared before it; after a successful run their new values are kept.
//! Input that does not end with `;` or `}` is treated as an expression and
//! printed.

use crate::{
    codegen,
    diagnostics::Diagnostic,
    error::{ZvarError, ZvarResult},
    lexer::{self, TokenKind},
    parser::{self, ast::Item},
    sema::{Options, Preset},
    span::Span,
    types::{EntityKind, Type},
    value::Value,
    vm::Vm,
};
use std::io::{BufRead, Write};

/// An entity that lives across REPL inputs.
#[derive(Debug, Clone)]
pub struct SessionVar {
    pub kind: EntityKind,
    pub number: u32,
    pub ty: Type,
    pub value: Value,
    pub doc: Option<String>,
}

/// Result of evaluating one input.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    Quit,
}

/// A failed input, with the source that was compiled so diagnostics can be
/// shown against it.
#[derive(Debug)]
pub struct EvalError {
    pub error: ZvarError,
    pub source: String,
    /// Where the user's input sits inside `source`, so positions can be
    /// reported relative to what the user typed.
    pub input: Option<InputMap>,
}

/// Location of the user's input inside the generated program.
#[derive(Debug, Clone)]
pub struct InputMap {
    pub text: String,
    /// Byte offset of the input in the generated source.
    pub offset: usize,
    /// Line of the generated source where the input starts.
    pub line: u32,
    /// Characters before the input on that line (for example `print(`).
    pub prefix_columns: u32,
}

impl InputMap {
    /// Translate a span of the generated source into a span of the input.
    fn remap(&self, span: Span) -> Option<Span> {
        if span.is_unknown()
            || span.start < self.offset
            || span.start > self.offset + self.text.len()
        {
            return None;
        }
        let start = span.start - self.offset;
        let end = (span.end.saturating_sub(self.offset)).clamp(start, self.text.len());
        let line = span.line.checked_sub(self.line)? + 1;
        let column = if line == 1 {
            span.column.saturating_sub(self.prefix_columns).max(1)
        } else {
            span.column
        };
        Some(Span::new(start, end, line, column))
    }
}

impl EvalError {
    fn new(error: ZvarError, source: String) -> Box<Self> {
        Box::new(EvalError {
            error,
            source,
            input: None,
        })
    }

    pub fn render(&self, color: bool) -> String {
        match &self.error {
            ZvarError::Compile(diags) => diags
                .iter()
                .map(|d| {
                    match self
                        .input
                        .as_ref()
                        .and_then(|m| Some((m, m.remap(d.span)?)))
                    {
                        Some((map, span)) => {
                            let mut local = d.clone();
                            local.span = span;
                            local.render(&map.text, "<repl>", color)
                        }
                        None => d.render(&self.source, "<repl>", color),
                    }
                })
                .collect::<Vec<_>>()
                .join("\n"),
            ZvarError::Runtime {
                message,
                function,
                span: Some(span),
            } => {
                let where_ = function
                    .as_deref()
                    .map(|f| format!(" in {}", f))
                    .unwrap_or_default();
                let text = format!("runtime error{}: {}", where_, message);
                match self.input.as_ref().and_then(|m| Some((m, m.remap(*span)?))) {
                    Some((map, span)) => {
                        Diagnostic::error(text, span).render(&map.text, "<repl>", color)
                    }
                    None => format!("error: {}\n", text),
                }
            }
            other => format!("error: {}\n", other),
        }
    }
}

#[derive(Debug, Default)]
pub struct Session {
    /// Function number and its source text, in definition order.
    functions: Vec<(u32, String)>,
    vars: Vec<SessionVar>,
    pub show_bytecode: bool,
}

/// Text before the user's statements in the generated program.
const MAIN_PREFIX: &str = "main {\n";

const HELP: &str = "\
Enter statements (int v$0 = 1;), expressions (v$0 * 2) or functions (fn f$0() { ... }).
Commands:
  :vars    list variables and constants with their values
  :funcs   list defined functions
  :reset   forget everything
  :help    show this text
  :quit    leave (also 'exit', 'quit' or Ctrl-D)
";

impl Session {
    pub fn new() -> Self {
        Session::default()
    }

    pub fn vars(&self) -> &[SessionVar] {
        &self.vars
    }

    /// Evaluate one complete input.
    pub fn eval(
        &mut self,
        input: &str,
        stdin: &mut dyn BufRead,
        out: &mut dyn Write,
    ) -> Result<Outcome, Box<EvalError>> {
        let input = input.trim();
        let io_error = |e: std::io::Error| EvalError::new(e.into(), String::new());
        match input {
            "" => return Ok(Outcome::Continue),
            ":quit" | ":q" | "exit" | "quit" => return Ok(Outcome::Quit),
            ":help" | ":h" => {
                out.write_all(HELP.as_bytes()).map_err(io_error)?;
                return Ok(Outcome::Continue);
            }
            ":reset" => {
                *self = Session {
                    show_bytecode: self.show_bytecode,
                    ..Session::default()
                };
                writeln!(out, "session cleared").map_err(io_error)?;
                return Ok(Outcome::Continue);
            }
            ":vars" => {
                if self.vars.is_empty() {
                    writeln!(out, "no variables").map_err(io_error)?;
                }
                for var in &self.vars {
                    let doc = var
                        .doc
                        .as_deref()
                        .map(|d| format!("  // {}", d.replace('\n', " / ")));
                    writeln!(
                        out,
                        "{} {} = {}{}",
                        var.ty,
                        var.kind.name(var.number),
                        var.value.repr(),
                        doc.unwrap_or_default()
                    )
                    .map_err(io_error)?;
                }
                return Ok(Outcome::Continue);
            }
            ":funcs" => {
                if self.functions.is_empty() {
                    writeln!(out, "no functions").map_err(io_error)?;
                }
                for (_, text) in &self.functions {
                    writeln!(out, "{}", text).map_err(io_error)?;
                }
                return Ok(Outcome::Continue);
            }
            _ if input.starts_with(':') => {
                writeln!(out, "unknown command {}; try :help", input).map_err(io_error)?;
                return Ok(Outcome::Continue);
            }
            _ => {}
        }

        if starts_with_function(input) {
            self.define_functions(input, out)?;
        } else {
            self.run_statements(input, stdin, out)?;
        }
        Ok(Outcome::Continue)
    }

    fn presets(&self) -> Options {
        Options {
            main_presets: self
                .vars
                .iter()
                .map(|v| Preset {
                    kind: v.kind,
                    number: v.number,
                    ty: v.ty.clone(),
                    doc: v.doc.clone(),
                })
                .collect(),
        }
    }

    fn program_source(&self, main_body: &str, functions: &[(u32, String)]) -> String {
        let mut source = format!("{}{}\n}}\n", MAIN_PREFIX, main_body);
        for (_, text) in functions {
            source.push('\n');
            source.push_str(text);
            source.push('\n');
        }
        source
    }

    fn define_functions(&mut self, input: &str, out: &mut dyn Write) -> Result<(), Box<EvalError>> {
        let fail = |error: ZvarError| EvalError::new(error, input.to_string());
        let (program, errors) = parser::parse(input);
        if !errors.is_empty() {
            return Err(fail(ZvarError::Compile(errors)));
        }
        let mut updated = self.functions.clone();
        let mut defined = Vec::new();
        for item in &program.items {
            let Item::Function(f) = item else {
                return Err(fail(ZvarError::Io(
                    "only functions can be defined together with other functions".into(),
                )));
            };
            let mut text = String::new();
            if let Some(doc) = &f.doc {
                for line in doc.lines() {
                    text.push_str(&format!("/// {}\n", line));
                }
            }
            text.push_str(&input[f.span.start..f.span.end]);
            let number = f.name.number;
            updated.retain(|(n, _)| *n != number);
            updated.push((number, text));
            defined.push(f.name.name());
        }
        let source = self.program_source("", &updated);
        crate::analyze_with(&source, &self.presets())
            .map_err(|error| EvalError::new(error, source.clone()))?;
        self.functions = updated;
        writeln!(out, "defined {}", defined.join(", ")).map_err(|e| fail(e.into()))?;
        Ok(())
    }

    fn run_statements(
        &mut self,
        input: &str,
        stdin: &mut dyn BufRead,
        out: &mut dyn Write,
    ) -> Result<(), Box<EvalError>> {
        let options = self.presets();
        // (main body, characters before the input on its first line)
        let mut attempts = Vec::new();
        if !input.ends_with(';') && !input.ends_with('}') {
            attempts.push((format!("print({});", input), "print(".len()));
            attempts.push((format!("{};", input), 0));
        } else {
            attempts.push((input.to_string(), 0));
        }

        let mut last_error = None;
        let mut compiled = None;
        for (body, prefix) in attempts {
            let source = self.program_source(&body, &self.functions);
            let map = InputMap {
                text: input.to_string(),
                offset: MAIN_PREFIX.len() + prefix,
                line: 2,
                prefix_columns: prefix as u32,
            };
            match crate::analyze_with(&source, &options) {
                Ok(result) => {
                    compiled = Some((result, map));
                    break;
                }
                Err(error) => {
                    last_error = Some(Box::new(EvalError {
                        error,
                        source,
                        input: Some(map),
                    }))
                }
            }
        }
        let Some(((program, info), map)) = compiled else {
            return Err(last_error.expect("at least one attempt"));
        };

        let bytecode = codegen::generate(&program, &info);
        if self.show_bytecode {
            write!(out, "{}", bytecode.disassemble())
                .map_err(|e| EvalError::new(e.into(), String::new()))?;
        }

        let initial: Vec<Value> = self.vars.iter().map(|v| v.value.clone()).collect();
        let preset_count = initial.len();
        let mut vm = Vm::new(bytecode);
        let locals = vm.run(initial, stdin, out).map_err(|error| {
            Box::new(EvalError {
                error,
                source: String::new(),
                input: Some(map.clone()),
            })
        })?;

        let main_locals = &info.main_info().locals;
        for (i, var) in self.vars.iter_mut().enumerate() {
            var.value = locals[i].clone();
            // describe(...) may have added documentation in this input.
            var.doc = main_locals[i].doc.clone();
        }
        for local in &main_locals[preset_count..] {
            if local.depth == 0 {
                // A declaration skipped by `ret;` never stored a value; give
                // it the type's default so the session stays well typed.
                let stored = &locals[local.slot as usize];
                let value = if value_has_type(stored, &local.ty) {
                    stored.clone()
                } else {
                    codegen::default_value(&local.ty)
                };
                self.vars.push(SessionVar {
                    kind: local.kind,
                    number: local.number,
                    ty: local.ty.clone(),
                    value,
                    doc: local.doc.clone(),
                });
            }
        }
        Ok(())
    }
}

fn value_has_type(value: &Value, ty: &Type) -> bool {
    matches!(
        (value, ty),
        (Value::Int(_), Type::Int)
            | (Value::Str(_), Type::Str)
            | (Value::Bool(_), Type::Bool)
            | (Value::Array(_), Type::Array(_))
    )
}

fn starts_with_function(input: &str) -> bool {
    let (tokens, _) = lexer::tokenize(input);
    tokens
        .iter()
        .find(|t| !t.kind.is_comment())
        .is_some_and(|t| t.kind == TokenKind::Fn)
}

/// True if `input` has unclosed `{`, `(` or `[`, or ends with a `///` line
/// (documentation for what comes next), so the REPL should read another line
/// before evaluating.
pub fn needs_more_input(input: &str) -> bool {
    let ends_with_doc = input
        .trim_end()
        .lines()
        .last()
        .is_some_and(|line| line.trim_start().starts_with("///"));
    if ends_with_doc {
        return true;
    }
    let mut depth: i64 = 0;
    let mut chars = input.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => in_string = false,
                '\n' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth -= 1,
            _ => {}
        }
    }
    depth > 0
}

/// Run the interactive loop on standard input and output.
pub fn run_interactive(show_bytecode: bool, color: bool) -> ZvarResult<()> {
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mut session = Session::new();
    session.show_bytecode = show_bytecode;

    writeln!(
        out,
        "0var {} REPL. Type :help for help, :quit to leave.",
        crate::VERSION
    )?;
    let mut buffer = String::new();
    loop {
        write!(
            out,
            "{}",
            if buffer.is_empty() {
                "0var> "
            } else {
                "....> "
            }
        )?;
        out.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            writeln!(out)?;
            break;
        }
        buffer.push_str(&line);
        if needs_more_input(&buffer) {
            continue;
        }
        let entry = std::mem::take(&mut buffer);
        match session.eval(&entry, &mut input, &mut out) {
            Ok(Outcome::Quit) => break,
            Ok(Outcome::Continue) => {}
            Err(err) => {
                out.flush()?;
                eprint!("{}", err.render(color));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(session: &mut Session, input: &str) -> Result<String, String> {
        let mut out = Vec::new();
        session
            .eval(input, &mut "".as_bytes(), &mut out)
            .map_err(|e| e.render(false))?;
        Ok(String::from_utf8(out).unwrap())
    }

    #[test]
    fn keeps_variables_between_inputs() {
        // KI-012
        let mut s = Session::new();
        assert_eq!(eval(&mut s, "int v$0 = 5;").unwrap(), "");
        assert_eq!(eval(&mut s, "v$0 += 1;").unwrap(), "");
        assert_eq!(eval(&mut s, "print(v$0);").unwrap(), "6\n");
        assert_eq!(eval(&mut s, "v$0 * 7").unwrap(), "42\n");
        assert_eq!(s.vars().len(), 1);
    }

    #[test]
    fn defines_and_redefines_functions() {
        let mut s = Session::new();
        assert_eq!(
            eval(
                &mut s,
                "/// Doubles\nfn f$0(v$0 int) -> int { ret v$0 * 2; }"
            )
            .unwrap(),
            "defined f$0\n"
        );
        assert_eq!(eval(&mut s, "f$0(21)").unwrap(), "42\n");
        eval(&mut s, "fn f$0(v$0 int) -> int { ret v$0 * 3; }").unwrap();
        assert_eq!(eval(&mut s, "f$0(2)").unwrap(), "6\n");
        assert!(eval(&mut s, ":funcs").unwrap().contains("v$0 * 3"));
    }

    #[test]
    fn errors_do_not_change_state() {
        let mut s = Session::new();
        eval(&mut s, "int v$0 = 1;").unwrap();
        let err = eval(&mut s, "v$0 = \"x\";").unwrap_err();
        assert!(
            err.contains("type mismatch: expected int, found str"),
            "{}",
            err
        );
        let err = eval(&mut s, "v$0 = 9; print(1 / 0);").unwrap_err();
        assert!(err.contains("division by zero"));
        assert_eq!(eval(&mut s, "v$0").unwrap(), "1\n");
        assert!(eval(&mut s, "int v$0 = 2;")
            .unwrap_err()
            .contains("already declared earlier in this session"));
    }

    #[test]
    fn supports_commands() {
        let mut s = Session::new();
        eval(&mut s, "/// count\nint v$0 = 3;").unwrap();
        eval(&mut s, "str c$1 = \"x\";").unwrap();
        assert_eq!(
            eval(&mut s, ":vars").unwrap(),
            "int v$0 = 3  // count\nstr c$1 = \"x\"\n"
        );
        assert!(eval(&mut s, ":help").unwrap().contains(":reset"));
        assert_eq!(eval(&mut s, ":reset").unwrap(), "session cleared\n");
        assert_eq!(eval(&mut s, ":vars").unwrap(), "no variables\n");
        assert!(eval(&mut s, ":nope").unwrap().contains("unknown command"));
        let mut out = Vec::new();
        assert_eq!(
            s.eval("exit", &mut "".as_bytes(), &mut out).unwrap(),
            Outcome::Quit
        );
    }

    #[test]
    fn skipped_declarations_get_typed_defaults() {
        let mut s = Session::new();
        eval(&mut s, "ret; str v$9 = \"a\"; int[] v$8 = [1];").unwrap();
        assert_eq!(eval(&mut s, "v$9 + \"b\"").unwrap(), "b\n");
        assert_eq!(eval(&mut s, "len(v$8)").unwrap(), "0\n");
    }

    #[test]
    fn describe_updates_session_documentation() {
        let mut s = Session::new();
        eval(&mut s, "int v$0 = 1;").unwrap();
        eval(&mut s, "describe(v$0, \"counter\");").unwrap();
        assert_eq!(eval(&mut s, ":vars").unwrap(), "int v$0 = 1  // counter\n");
    }

    #[test]
    fn block_variables_are_not_kept() {
        let mut s = Session::new();
        eval(&mut s, "if (true) { int v$1 = 1; }").unwrap();
        assert!(s.vars().is_empty());
    }

    #[test]
    fn error_positions_are_relative_to_the_input() {
        let mut s = Session::new();
        let err = eval(&mut s, "v$0 = \"x\";").unwrap_err();
        assert!(err.contains("--> <repl>:1:1"), "{}", err);
        assert!(err.contains("1 | v$0 = \"x\";"), "{}", err);
        let err = eval(&mut s, "1 + true").unwrap_err();
        assert!(err.contains("<repl>:1:1"), "{}", err);
        let err = eval(&mut s, "print(1 / 0);").unwrap_err();
        assert!(
            err.contains("error: runtime error in main: division by zero"),
            "{}",
            err
        );
        assert!(err.contains("<repl>:1:7"), "{}", err);
    }

    #[test]
    fn detects_incomplete_input() {
        assert!(needs_more_input("/// Doubles"));
        assert!(!needs_more_input("/// Doubles\nfn f$0() { }"));
        assert!(needs_more_input("fn f$0() {"));
        assert!(needs_more_input("print(1,"));
        assert!(!needs_more_input("print(\"{\");"));
        assert!(!needs_more_input("int v$0 = 1; // {"));
        assert!(!needs_more_input("main { }"));
    }

    #[test]
    fn shows_bytecode_when_asked() {
        let mut s = Session::new();
        s.show_bytecode = true;
        assert!(eval(&mut s, "print(1);").unwrap().contains("PUSH 1"));
    }
}
