//! End-to-end tests of the `zvar` binary.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_zvar");

/// A fresh scratch directory per test.
fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zvar-cli-{}-{}", std::process::id(), test));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, contents: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, contents).unwrap();
    path
}

fn zvar(args: &[&str]) -> Output {
    zvar_with_input(args, "")
}

fn zvar_with_input(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(BIN)
        .args(args)
        .env_remove("NO_COLOR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start zvar");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

const GOOD: &str = "/// Doubles its argument\nfn f$0(v$0 int) -> int {\n    ret v$0 * 2;\n}\n\nmain {\n    /// The answer\n    int v$0 = f$0(21);\n    print(v$0);\n}\n";

#[test]
fn run_prints_program_output() {
    let dir = scratch("run");
    let file = write(&dir, "good.0var", GOOD);
    let out = zvar(&["run", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "42\n");
}

#[test]
fn run_passes_standard_input_to_read() {
    let dir = scratch("stdin");
    let file = write(
        &dir,
        "echo.zvar",
        "main { str v$0 = read(); print(\"got \" + v$0); }",
    );
    let out = zvar_with_input(&["run", file.to_str().unwrap()], "abc\n");
    assert_eq!(stdout(&out), "got abc\n");
}

#[test]
fn compile_errors_show_excerpts_and_exit_with_failure() {
    let dir = scratch("errors");
    let file = write(
        &dir,
        "bad.0var",
        "main {\n    int v$0 = true;\n    print(v$1);\n}\n",
    );
    let out = zvar(&["check", file.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    let err = stderr(&out);
    assert!(
        err.contains("error: type mismatch: expected int, found bool"),
        "{}",
        err
    );
    assert!(err.contains("bad.0var:2:15"), "{}", err);
    assert!(err.contains("2 |     int v$0 = true;"), "{}", err);
    assert!(err.contains("^^^^"), "{}", err);
    assert!(
        err.contains("error: v$1 is not declared in this scope"),
        "{}",
        err
    );
    assert!(err.contains("2 errors in"), "{}", err);
    assert!(
        !err.contains('\x1b'),
        "no color when stderr is not a terminal"
    );
}

#[test]
fn runtime_errors_exit_with_failure() {
    let dir = scratch("runtime");
    let file = write(
        &dir,
        "div.0var",
        "main {\n    int v$0 = 0;\n    print(1 / v$0);\n}\n",
    );
    let out = zvar(&["run", file.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("error: runtime error in main: division by zero"));
    assert!(stderr(&out).contains("div.0var:3:11"));
}

#[test]
fn check_accepts_several_files() {
    let dir = scratch("check");
    let a = write(&dir, "a.0var", GOOD);
    let b = write(&dir, "b.zvar", GOOD);
    let out = zvar(&["check", a.to_str().unwrap(), b.to_str().unwrap()]);
    assert!(out.status.success());
    assert_eq!(stdout(&out).lines().count(), 2);
    assert!(stdout(&out).starts_with("ok: "));
}

#[test]
fn compiled_bytecode_runs_the_same() {
    let dir = scratch("compile");
    let file = write(&dir, "good.0var", GOOD);
    let out = zvar(&["compile", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    let zbc = dir.join("good.zbc");
    assert!(zbc.exists());
    assert!(stderr(&out).contains("wrote"));
    let run = zvar(&["run", zbc.to_str().unwrap()]);
    assert_eq!(stdout(&run), "42\n");

    let custom = dir.join("custom.zbc");
    let out = zvar(&[
        "compile",
        file.to_str().unwrap(),
        "-o",
        custom.to_str().unwrap(),
        "--disasm",
    ]);
    assert!(stdout(&out).contains("== f$0 (index 0, 1 param, 1 slot) =="));
    assert!(custom.exists());

    let broken = write(&dir, "broken.zbc", "not bytecode");
    let out = zvar(&["run", broken.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("invalid bytecode"));
}

#[test]
fn run_disasm_and_trace() {
    let dir = scratch("disasm");
    let file = write(&dir, "good.0var", GOOD);
    let out = zvar(&["run", "--disasm", file.to_str().unwrap()]);
    assert!(stdout(&out).contains("CALL 0"));
    assert!(stdout(&out).ends_with("42\n"));
    let out = zvar(&["run", "--trace", file.to_str().unwrap()]);
    assert_eq!(stdout(&out), "42\n");
    assert!(stderr(&out).contains("RETURN_VALUE"));
}

#[test]
fn fmt_check_and_write() {
    let dir = scratch("fmt");
    let file = write(&dir, "messy.0var", "main{print(1+2);}");
    let path = file.to_str().unwrap();

    let out = zvar(&["fmt", path]);
    assert_eq!(stdout(&out), "main {\n    print(1 + 2);\n}\n");

    let out = zvar(&["fmt", "--check", path]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout(&out).contains("would reformat"));

    let out = zvar(&["fmt", "--write", path]);
    assert!(out.status.success());
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "main {\n    print(1 + 2);\n}\n"
    );
    assert!(zvar(&["fmt", "--check", path]).status.success());
}

#[test]
fn lint_reports_warnings_and_deny_fails() {
    let dir = scratch("lint");
    let file = write(&dir, "lint.0var", "fn f$2() { }\nmain { int v$3 = 1; }\n");
    let path = file.to_str().unwrap();
    let out = zvar(&["lint", path]);
    assert!(out.status.success());
    let err = stderr(&out);
    for code in ["uncalled", "undocumented", "unused", "numbering"] {
        assert!(
            err.contains(&format!("warning[{}]", code)),
            "{} missing:\n{}",
            code,
            err
        );
    }
    assert!(zvar(&["lint", "-D", path]).status.code() == Some(1));

    let clean = write(&dir, "clean.0var", GOOD);
    let out = zvar(&["lint", "-D", clean.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stderr(&out).contains("no warnings"));
}

#[test]
fn info_and_doc_describe_entities() {
    let dir = scratch("doc");
    let file = write(&dir, "good.0var", GOOD);
    let path = file.to_str().unwrap();

    let out = zvar(&["info", path]);
    assert!(stdout(&out).contains("f$0(v$0 int) -> int"));
    assert!(stdout(&out).contains("The answer"));

    let out = zvar(&["doc", path]);
    assert!(stdout(&out).starts_with("# good.0var"));
    assert!(stdout(&out).contains("| `v$0` | variable | `int` | 8 | The answer |"));

    let md = dir.join("good.md");
    let out = zvar(&["doc", path, "-o", md.to_str().unwrap()]);
    assert!(out.status.success());
    assert!(fs::read_to_string(md)
        .unwrap()
        .contains("Doubles its argument"));
}

#[test]
fn renumber_prints_or_writes() {
    let dir = scratch("renumber");
    let file = write(
        &dir,
        "gaps.0var",
        "fn f$5(v$9 int) -> int { ret v$9; }\nmain { print(f$5(1)); }\n",
    );
    let path = file.to_str().unwrap();
    let out = zvar(&["renumber", path]);
    assert_eq!(
        stdout(&out),
        "fn f$0(v$0 int) -> int { ret v$0; }\nmain { print(f$0(1)); }\n"
    );
    assert!(zvar(&["renumber", "--write", path]).status.success());
    assert!(fs::read_to_string(&file)
        .unwrap()
        .starts_with("fn f$0(v$0 int)"));
}

#[test]
fn repl_keeps_state_and_prints_expressions() {
    let session = "int v$0 = 20;\nfn f$0(v$0 int) -> int {\n    ret v$0 + 1;\n}\nv$0 += 1;\nf$0(v$0) * 2\n:vars\nprint(v$9);\n:quit\n";
    let out = zvar_with_input(&["repl"], session);
    assert!(out.status.success());
    let text = stdout(&out);
    assert!(text.contains("defined f$0"), "{}", text);
    assert!(text.contains("44\n"), "{}", text);
    assert!(text.contains("int v$0 = 21"), "{}", text);
    assert!(
        stderr(&out).contains("v$9 is not declared"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn rejects_bad_paths_and_extensions() {
    let out = zvar(&["run", "program.txt"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("unsupported file extension '.txt'"));
    let out = zvar(&["check", "missing.0var"]);
    assert!(stderr(&out).contains("cannot read missing.0var"));
}

#[test]
fn help_lists_every_command() {
    let out = zvar(&["--help"]);
    let text = stdout(&out);
    for cmd in [
        "run", "compile", "check", "lint", "info", "doc", "fmt", "renumber", "repl",
    ] {
        assert!(text.contains(cmd), "{} missing from help", cmd);
    }
}

#[test]
fn multi_file_commands_continue_after_a_bad_file() {
    let dir = scratch("multi");
    let good = write(&dir, "good.0var", GOOD);
    let out = zvar(&["check", "missing.0var", good.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("cannot read missing.0var"));
    assert!(
        stdout(&out).contains("ok: "),
        "the good file is still checked"
    );

    let bad = write(&dir, "bad.0var", "main { int v$0 = true; }");
    let out = zvar(&["lint", bad.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(!stderr(&out).contains("no warnings"));
}
