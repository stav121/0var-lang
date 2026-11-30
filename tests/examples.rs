//! Runs every program under `examples/` and compares its output with the
//! `.out` file next to it. A `.in` file next to a program is used as its
//! standard input.
//!
//! The same programs also check that formatting, renumbering and the
//! bytecode file format do not change behaviour.

use std::fs;
use std::path::{Path, PathBuf};
use zvar_lang::{codegen::file, run_program, run_source, tools};

fn examples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples")
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {}", dir.display(), e))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| zvar_lang::SOURCE_EXTENSIONS.contains(&e))
        {
            out.push(path);
        }
    }
}

fn sources() -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect(&examples_dir(), &mut out);
    out
}

fn sibling(path: &Path, ext: &str) -> PathBuf {
    path.with_extension(ext)
}

fn input_for(path: &Path) -> String {
    fs::read_to_string(sibling(path, "in")).unwrap_or_default()
}

fn expected_for(path: &Path) -> String {
    let out = sibling(path, "out");
    fs::read_to_string(&out).unwrap_or_else(|_| {
        panic!(
            "{} has no expected output file {}",
            path.display(),
            out.display()
        )
    })
}

fn name(path: &Path) -> String {
    path.strip_prefix(env!("CARGO_MANIFEST_DIR"))
        .unwrap_or(path)
        .display()
        .to_string()
}

/// Run `check` on every example and panic with all failures at once.
fn for_each_example(check: impl Fn(&Path, &str) -> Result<(), String>) {
    let failures: Vec<String> = sources()
        .iter()
        .filter_map(|path| {
            let source = fs::read_to_string(path).unwrap();
            check(path, &source)
                .err()
                .map(|e| format!("{}: {}", name(path), e))
        })
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

#[test]
fn there_are_examples_for_both_extensions() {
    let all = sources();
    assert!(
        all.len() >= 20,
        "expected at least 20 examples, found {}",
        all.len()
    );
    for ext in zvar_lang::SOURCE_EXTENSIONS {
        assert!(
            all.iter().any(|p| p.extension().unwrap() == ext),
            "no .{} example",
            ext
        );
    }
}

#[test]
fn every_example_prints_its_expected_output() {
    for_each_example(|path, source| {
        let actual = run_source(source, &input_for(path)).map_err(|e| e.to_string())?;
        let expected = expected_for(path);
        if actual == expected {
            Ok(())
        } else {
            Err(format!("expected:\n{}\nactual:\n{}", expected, actual))
        }
    });
}

#[test]
fn every_example_is_formatted() {
    for_each_example(|_, source| {
        let formatted = tools::fmt::format_source(source).map_err(|d| format!("{:?}", d))?;
        if formatted == source {
            Ok(())
        } else {
            Err("not formatted; run `zvar fmt --write` on it".into())
        }
    });
}

#[test]
fn formatting_is_idempotent_and_keeps_behaviour() {
    for_each_example(|path, source| {
        // Mangle indentation and line spacing only; string literals never
        // contain a line break, so they are left intact.
        let messy: String = source
            .lines()
            .map(|line| format!("\t {}\n\n\n", line.trim_start()))
            .collect();
        let once = tools::fmt::format_source(&messy).map_err(|d| format!("{:?}", d))?;
        let twice = tools::fmt::format_source(&once).map_err(|d| format!("{:?}", d))?;
        if once != twice {
            return Err("formatting twice gives a different result".into());
        }
        let actual = run_source(&once, &input_for(path)).map_err(|e| e.to_string())?;
        if actual != expected_for(path) {
            return Err("formatted program prints something else".into());
        }
        Ok(())
    });
}

#[test]
fn renumbering_keeps_behaviour() {
    for_each_example(|path, source| {
        let renumbered = tools::renumber::renumber(source).map_err(|e| e.to_string())?;
        let actual = run_source(&renumbered, &input_for(path)).map_err(|e| e.to_string())?;
        if actual != expected_for(path) {
            return Err(format!("renumbered program prints:\n{}", actual));
        }
        let again = tools::renumber::renumber(&renumbered).map_err(|e| e.to_string())?;
        if again != renumbered {
            return Err("renumbering twice gives a different result".into());
        }
        Ok(())
    });
}

#[test]
fn bytecode_files_round_trip() {
    for_each_example(|path, source| {
        let program = zvar_lang::compile(source).map_err(|e| e.to_string())?;
        let decoded = file::decode(&file::encode(&program)).map_err(|e| e.to_string())?;
        if decoded.code != program.code {
            return Err("decoded code differs".into());
        }
        let actual = run_program(decoded, &input_for(path)).map_err(|e| e.to_string())?;
        if actual != expected_for(path) {
            return Err("program loaded from bytecode prints something else".into());
        }
        Ok(())
    });
}

#[test]
fn documentation_tools_accept_every_example() {
    for_each_example(|path, source| {
        let (_, info) = zvar_lang::analyze(source).map_err(|e| e.to_string())?;
        let doc = tools::doc::markdown(&info, &name(path));
        if !doc.contains("## main") {
            return Err("doc output has no main section".into());
        }
        let _ = tools::info::report(&info, false);
        let _ = tools::lint::lint(&info, tools::lint::LintOptions { strict: true });
        Ok(())
    });
}

#[test]
fn every_example_is_lint_clean() {
    for_each_example(|_, source| {
        let (_, info) = zvar_lang::analyze(source).map_err(|e| e.to_string())?;
        let warnings = tools::lint::lint(&info, tools::lint::LintOptions::default());
        if warnings.is_empty() {
            Ok(())
        } else {
            let list: Vec<String> = warnings.iter().map(|w| w.to_string()).collect();
            Err(list.join("\n"))
        }
    });
}
