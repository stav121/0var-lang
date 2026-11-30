//! Command-line interface (`zvar`).

use crate::{
    codegen::{self, file},
    diagnostics::{render_all, Diagnostic},
    error::ZvarError,
    tools,
    vm::Vm,
};
use clap::{Parser, Subcommand};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

#[derive(Parser, Debug)]
#[command(
    name = "zvar",
    version,
    about = "Compiler and toolchain for 0var, a programming language without names",
    after_help = "Source files use the .0var or .zvar extension; compiled bytecode uses .zbc.\n\
                  Documentation: docs/README.md in the repository."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,

    /// Disable colored diagnostics (the NO_COLOR environment variable also works)
    #[arg(long, global = true)]
    pub no_color: bool,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Compile and run a program (.0var/.zvar source or .zbc bytecode)
    Run {
        file: PathBuf,
        /// Print the bytecode before running
        #[arg(long)]
        disasm: bool,
        /// Trace every executed instruction to stderr
        #[arg(long, alias = "debug")]
        trace: bool,
    },
    /// Compile a program to a bytecode file
    Compile {
        file: PathBuf,
        /// Output path (default: the input path with a .zbc extension)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Print the bytecode
        #[arg(long)]
        disasm: bool,
    },
    /// Check programs for errors without running them
    Check {
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Report unused, uncalled and undocumented entities and numbering gaps
    Lint {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Also require documentation on every parameter, variable and constant
        #[arg(long)]
        strict: bool,
        /// Exit with status 1 if there are warnings
        #[arg(short = 'D', long)]
        deny_warnings: bool,
    },
    /// List every entity with its role, type and documentation
    Info {
        file: PathBuf,
        /// Show only documented entities
        #[arg(long)]
        docs_only: bool,
    },
    /// Write a Markdown reference of every entity
    Doc {
        file: PathBuf,
        /// Output file (default: standard output)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Format source files
    Fmt {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Report files that would change and exit with status 1; write nothing
        #[arg(long, conflicts_with = "write")]
        check: bool,
        /// Rewrite the files in place instead of printing the result
        #[arg(short, long)]
        write: bool,
    },
    /// Renumber entities to close gaps (f$0.., and v$0../c$0.. per function)
    Renumber {
        file: PathBuf,
        /// Rewrite the file in place instead of printing the result
        #[arg(short, long)]
        write: bool,
    },
    /// Start an interactive session
    Repl {
        /// Print the bytecode of every input
        #[arg(long)]
        show_bytecode: bool,
    },
}

/// Exit status for a failed command.
const FAILURE: i32 = 1;

/// Run the command and return the process exit status.
pub fn run(cli: Cli) -> i32 {
    let color =
        !cli.no_color && std::env::var_os("NO_COLOR").is_none() && std::io::stderr().is_terminal();
    let ctx = Ctx { color };
    match ctx.dispatch(cli.command) {
        Ok(status) => status,
        Err(message) => {
            eprintln!("error: {}", message);
            FAILURE
        }
    }
}

struct Ctx {
    color: bool,
}

/// A command either finishes with an exit status or fails with a message
/// that has not been printed yet.
type CmdResult = Result<i32, String>;

impl Ctx {
    fn dispatch(&self, command: Command) -> CmdResult {
        match command {
            Command::Run {
                file,
                disasm,
                trace,
            } => self.run_file(&file, disasm, trace),
            Command::Compile {
                file,
                output,
                disasm,
            } => self.compile(&file, output, disasm),
            Command::Check { files } => self.check(&files),
            Command::Lint {
                files,
                strict,
                deny_warnings,
            } => self.lint(&files, strict, deny_warnings),
            Command::Info { file, docs_only } => {
                let source = read_source(&file)?;
                match crate::analyze(&source) {
                    Ok((_, info)) => {
                        emit(&tools::info::report(&info, docs_only));
                        Ok(0)
                    }
                    Err(e) => Ok(self.report(&e, &source, &file)),
                }
            }
            Command::Doc { file, output } => {
                let source = read_source(&file)?;
                let info = match crate::analyze(&source) {
                    Ok((_, info)) => info,
                    Err(e) => return Ok(self.report(&e, &source, &file)),
                };
                let title = file.file_name().map_or_else(
                    || file.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                let markdown = tools::doc::markdown(&info, &title);
                match output {
                    Some(path) => {
                        write_file(&path, markdown.as_bytes())?;
                        eprintln!("wrote {}", path.display());
                    }
                    None => emit(&markdown),
                }
                Ok(0)
            }
            Command::Fmt {
                files,
                check,
                write,
            } => self.fmt(&files, check, write),
            Command::Renumber { file, write } => {
                let source = read_source(&file)?;
                match tools::renumber::renumber(&source) {
                    Ok(output) => {
                        if write {
                            if output != source {
                                write_file(&file, output.as_bytes())?;
                            }
                            eprintln!("renumbered {}", file.display());
                        } else {
                            emit(&output);
                        }
                        Ok(0)
                    }
                    Err(e) => Ok(self.report(&e, &source, &file)),
                }
            }
            Command::Repl { show_bytecode } => {
                crate::repl::run_interactive(show_bytecode, self.color)
                    .map_err(|e| e.to_string())?;
                Ok(0)
            }
        }
    }

    /// Print an error (with source excerpts for compile errors) and return
    /// the failure status.
    fn report(&self, error: &ZvarError, source: &str, path: &Path) -> i32 {
        let path = path.display().to_string();
        match error {
            ZvarError::Compile(diags) => {
                eprint!("{}", render_all(diags, source, &path, self.color));
                let n = diags.len();
                eprintln!("\n{} error{} in {}", n, if n == 1 { "" } else { "s" }, path);
            }
            ZvarError::Runtime {
                message,
                function,
                span: Some(span),
            } if !source.is_empty() && !span.is_unknown() => {
                let where_ = function
                    .as_deref()
                    .map(|f| format!(" in {}", f))
                    .unwrap_or_default();
                let d = Diagnostic::error(format!("runtime error{}: {}", where_, message), *span);
                eprint!("{}", d.render(source, &path, self.color));
            }
            other => eprintln!("error: {}", other),
        }
        FAILURE
    }

    fn run_file(&self, path: &Path, disasm: bool, trace: bool) -> CmdResult {
        let (program, source) = if has_extension(path, file::EXTENSION) {
            let bytes = std::fs::read(path)
                .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
            match file::decode(&bytes) {
                Ok(program) => (program, String::new()),
                Err(e) => return Ok(self.report(&e, "", path)),
            }
        } else {
            let source = read_source(path)?;
            match crate::compile(&source) {
                Ok(program) => (program, source),
                Err(e) => return Ok(self.report(&e, &source, path)),
            }
        };
        if disasm {
            emit(&program.disassemble());
        }
        let mut vm = Vm::new(program);
        vm.set_trace(trace);
        match vm.run_stdio() {
            Ok(_) => Ok(0),
            Err(e) => Ok(self.report(&e, &source, path)),
        }
    }

    fn compile(&self, path: &Path, output: Option<PathBuf>, disasm: bool) -> CmdResult {
        let source = read_source(path)?;
        let program: codegen::Program = match crate::compile(&source) {
            Ok(p) => p,
            Err(e) => return Ok(self.report(&e, &source, path)),
        };
        if disasm {
            emit(&program.disassemble());
        }
        let output = output.unwrap_or_else(|| path.with_extension(file::EXTENSION));
        write_file(&output, &file::encode(&program))?;
        eprintln!(
            "wrote {} ({} instructions, {} functions)",
            output.display(),
            program.code.len(),
            program.functions.len()
        );
        Ok(0)
    }

    fn check(&self, files: &[PathBuf]) -> CmdResult {
        let mut status = 0;
        for path in files {
            let source = match read_source(path) {
                Ok(source) => source,
                Err(message) => {
                    eprintln!("error: {}", message);
                    status = FAILURE;
                    continue;
                }
            };
            match crate::analyze(&source) {
                Ok(_) => emit(&format!("ok: {}\n", path.display())),
                Err(e) => status = self.report(&e, &source, path),
            }
        }
        Ok(status)
    }

    fn lint(&self, files: &[PathBuf], strict: bool, deny: bool) -> CmdResult {
        let mut status = 0;
        let mut total = 0;
        for path in files {
            let source = match read_source(path) {
                Ok(source) => source,
                Err(message) => {
                    eprintln!("error: {}", message);
                    status = FAILURE;
                    continue;
                }
            };
            let info = match crate::analyze(&source) {
                Ok((_, info)) => info,
                Err(e) => {
                    status = self.report(&e, &source, path);
                    continue;
                }
            };
            let warnings = tools::lint::lint(&info, tools::lint::LintOptions { strict });
            total += warnings.len();
            if !warnings.is_empty() {
                eprintln!(
                    "{}",
                    render_all(&warnings, &source, &path.display().to_string(), self.color)
                );
            }
        }
        if total == 0 {
            if status == 0 {
                eprintln!("no warnings");
            }
        } else {
            eprintln!("{} warning{}", total, if total == 1 { "" } else { "s" });
            if deny {
                status = FAILURE;
            }
        }
        Ok(status)
    }

    fn fmt(&self, files: &[PathBuf], check: bool, write: bool) -> CmdResult {
        let mut status = 0;
        for path in files {
            let source = match read_source(path) {
                Ok(source) => source,
                Err(message) => {
                    eprintln!("error: {}", message);
                    status = FAILURE;
                    continue;
                }
            };
            let formatted = match tools::fmt::format_source(&source) {
                Ok(f) => f,
                Err(diags) => {
                    status = self.report(&ZvarError::Compile(diags), &source, path);
                    continue;
                }
            };
            let changed = formatted != source;
            if check {
                if changed {
                    emit(&format!("would reformat {}\n", path.display()));
                    status = FAILURE;
                }
            } else if write {
                if changed {
                    write_file(path, formatted.as_bytes())?;
                    emit(&format!("formatted {}\n", path.display()));
                }
            } else {
                emit(&formatted);
            }
        }
        Ok(status)
    }
}

/// Write to standard output. A closed pipe (for example `zvar doc f | head`)
/// ends the process quietly instead of panicking.
fn emit(text: &str) {
    use std::io::Write;
    let mut stdout = std::io::stdout().lock();
    if let Err(e) = stdout
        .write_all(text.as_bytes())
        .and_then(|_| stdout.flush())
    {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            std::process::exit(0);
        }
        eprintln!("error: cannot write to standard output: {}", e);
        std::process::exit(FAILURE);
    }
}

fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some(ext)
}

/// Read a source file, checking its extension first.
fn read_source(path: &Path) -> Result<String, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !crate::SOURCE_EXTENSIONS.contains(&ext) {
        return Err(if ext.is_empty() {
            format!(
                "{} has no extension; expected .0var or .zvar",
                path.display()
            )
        } else {
            format!(
                "unsupported file extension '.{}' for {}; expected .0var or .zvar",
                ext,
                path.display()
            )
        });
    }
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {}", path.display(), e))
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("cannot write {}: {}", path.display(), e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_subcommands_and_aliases() {
        let cli = Cli::parse_from(["zvar", "run", "a.0var", "--debug"]);
        assert!(matches!(cli.command, Command::Run { trace: true, .. }));
        let cli = Cli::parse_from(["zvar", "--no-color", "fmt", "--check", "a.0var", "b.zvar"]);
        assert!(cli.no_color);
        assert!(
            matches!(cli.command, Command::Fmt { check: true, ref files, .. } if files.len() == 2)
        );
        assert!(Cli::try_parse_from(["zvar", "fmt", "--check", "--write", "a.0var"]).is_err());
    }

    #[test]
    fn rejects_unknown_extensions() {
        assert!(read_source(Path::new("x.txt"))
            .unwrap_err()
            .contains("unsupported file extension '.txt'"));
        assert!(read_source(Path::new("x"))
            .unwrap_err()
            .contains("has no extension"));
    }
}
