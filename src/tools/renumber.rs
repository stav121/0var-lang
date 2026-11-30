//! `zvar renumber`: compact entity numbers.
//!
//! Functions become `f$0, f$1, ...` in source order. Inside each function,
//! parameters and declarations become `v$0, v$1, ...` and `c$0, c$1, ...` in
//! declaration order. Only entity tokens are rewritten, so comments and
//! formatting are kept. Text inside comments and strings is not changed.

use crate::{error::ZvarResult, span::Span, types::EntityKind, ZvarError};
use std::collections::HashMap;

/// Renumber the entities in `source`. The source must compile.
pub fn renumber(source: &str) -> ZvarResult<String> {
    let (_, info) = crate::analyze(source)?;
    let mut replacements: Vec<(Span, String)> = Vec::new();

    let mut next_function = 0u32;
    for (index, f) in info.functions.iter().enumerate() {
        if index == info.main {
            continue;
        }
        let new_name = EntityKind::Function.name(next_function);
        next_function += 1;
        replacements.extend(f.refs.iter().map(|&span| (span, new_name.clone())));
    }

    for f in &info.functions {
        let mut counters: HashMap<EntityKind, u32> = HashMap::new();
        for local in &f.locals {
            let counter = counters.entry(local.kind).or_insert(0);
            let new_name = local.kind.name(*counter);
            *counter += 1;
            replacements.extend(local.refs.iter().map(|&span| (span, new_name.clone())));
        }
    }

    replacements.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
    replacements.dedup_by_key(|(span, _)| span.start);

    let mut output = source.to_string();
    for (span, text) in replacements {
        output.replace_range(span.start..span.end, &text);
    }

    // The rewrite must not change meaning; a failure here is a bug.
    if let Err(err) = crate::analyze(&output) {
        return Err(ZvarError::Io(format!(
            "internal error: renumbered source no longer compiles: {}",
            err
        )));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacts_numbers_per_function_and_keeps_comments() {
        let source = "\
/// Doubles v$7
fn f$4(v$7 int) -> int {
    int c$3 = 2; // factor
    ret v$7 * c$3;
}

main {
    int v$9 = f$4(5);
    describe(v$9, \"result of f$4\");
    if (true) { int v$2 = v$9; print(v$2); }
    describe(f$4, \"x\");
}
";
        let expected = "\
/// Doubles v$7
fn f$0(v$0 int) -> int {
    int c$0 = 2; // factor
    ret v$0 * c$0;
}

main {
    int v$0 = f$0(5);
    describe(v$0, \"result of f$4\");
    if (true) { int v$1 = v$0; print(v$1); }
    describe(f$0, \"x\");
}
";
        assert_eq!(renumber(source).unwrap(), expected);
    }

    #[test]
    fn preserves_program_output() {
        let source = "fn f$8(v$3 int, v$1 int) -> int { ret v$3 - v$1; }\nfn f$2() -> int { ret f$8(10, 3); }\nmain { int v$5 = f$2(); print(v$5); }";
        let renumbered = renumber(source).unwrap();
        assert!(renumbered.contains("fn f$0(v$0 int, v$1 int)"));
        assert!(renumbered.contains("fn f$1() -> int { ret f$0(10, 3); }"));
        assert_eq!(
            crate::run_source(&renumbered, "").unwrap(),
            crate::run_source(source, "").unwrap()
        );
    }

    #[test]
    fn rejects_programs_with_errors() {
        assert!(renumber("main { print(v$0); }").is_err());
    }
}
