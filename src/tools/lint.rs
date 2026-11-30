//! `zvar lint`: warnings about entities.
//!
//! | Code | Warns about |
//! |---|---|
//! | `unused` | a variable, constant or parameter that is never read |
//! | `uncalled` | a function that is never called from another function or main |
//! | `undocumented` | a function without `///` or `describe` (with `--strict`, also every local) |
//! | `numbering` | numbers with gaps, which `zvar renumber` closes |

use crate::{
    diagnostics::Diagnostic,
    sema::{FunctionInfo, ProgramInfo},
    span::Span,
    types::EntityKind,
};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, Default)]
pub struct LintOptions {
    /// Also require documentation on every parameter, variable and constant.
    pub strict: bool,
}

pub fn lint(info: &ProgramInfo, options: LintOptions) -> Vec<Diagnostic> {
    let mut warnings = Vec::new();

    let functions: Vec<(usize, &FunctionInfo)> = info
        .functions
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != info.main)
        .collect();

    for &(_, f) in &functions {
        if f.external_calls == 0 {
            warnings.push(
                Diagnostic::warning(
                    "uncalled",
                    format!("{} is never called", f.name),
                    f.name_span,
                )
                .with_help("remove it, or call it from main or another function"),
            );
        }
        if f.doc.is_none() {
            warnings.push(
                Diagnostic::warning(
                    "undocumented",
                    format!("{} has no documentation", f.name),
                    f.name_span,
                )
                .with_help(format!(
                    "add a /// comment above it or call describe({}, \"...\")",
                    f.name
                )),
            );
        }
    }

    let numbers: BTreeSet<u32> = functions.iter().filter_map(|(_, f)| f.number).collect();
    if let Some(missing) = gaps(&numbers, EntityKind::Function) {
        let span = functions
            .first()
            .map_or(Span::default(), |(_, f)| f.name_span);
        warnings.push(numbering_warning(
            format!("function numbers are not contiguous: missing {}", missing),
            span,
        ));
    }

    for f in &info.functions {
        locals(f, options, &mut warnings);
    }

    warnings.sort_by_key(|d| d.span.start);
    warnings
}

fn locals(f: &FunctionInfo, options: LintOptions, warnings: &mut Vec<Diagnostic>) {
    for local in &f.locals {
        if local.span.is_unknown() {
            continue; // REPL preset
        }
        let name = local.name();
        if local.reads == 0 {
            let message = if local.is_param {
                format!("parameter {} is never used", name)
            } else {
                format!("{} is never read", name)
            };
            warnings.push(Diagnostic::warning("unused", message, local.span));
        }
        if options.strict && local.doc.is_none() {
            warnings.push(
                Diagnostic::warning(
                    "undocumented",
                    format!("{} in {} has no documentation", name, f.name),
                    local.span,
                )
                .with_help(format!(
                    "add a /// comment above the declaration or call describe({}, \"...\")",
                    name
                )),
            );
        }
    }

    for kind in [EntityKind::Variable, EntityKind::Constant] {
        let numbers: BTreeSet<u32> = f
            .locals
            .iter()
            .filter(|l| l.kind == kind && !l.span.is_unknown())
            .map(|l| l.number)
            .collect();
        if let Some(missing) = gaps(&numbers, kind) {
            let what = match kind {
                EntityKind::Constant => "constant",
                _ => "variable",
            };
            warnings.push(numbering_warning(
                format!(
                    "{} numbers in {} are not contiguous: missing {}",
                    what, f.name, missing
                ),
                f.name_span,
            ));
        }
    }
}

/// The numbers missing from `0..=max`, listed as entity names. At most five
/// are listed.
fn gaps(numbers: &BTreeSet<u32>, kind: EntityKind) -> Option<String> {
    let max = *numbers.iter().next_back()?;
    // Every number below max that is not used. Computed from the count, so a
    // huge entity number such as v$4294967295 costs nothing extra.
    let total_missing = u64::from(max) + 1 - numbers.len() as u64;
    if total_missing == 0 {
        return None;
    }
    let mut listed = Vec::new();
    let mut expected = 0u32;
    'walk: for &n in numbers {
        while expected < n {
            if listed.len() == 5 {
                break 'walk;
            }
            listed.push(kind.name(expected));
            expected += 1;
        }
        expected = n.saturating_add(1);
    }
    if total_missing > listed.len() as u64 {
        listed.push(format!("and {} more", total_missing - listed.len() as u64));
    }
    Some(listed.join(", "))
}

fn numbering_warning(message: String, span: Span) -> Diagnostic {
    Diagnostic::warning("numbering", message, span)
        .with_help("run 'zvar renumber --write FILE' to close the gaps")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warnings(source: &str, strict: bool) -> Vec<String> {
        let (_, info) = crate::analyze(source).unwrap();
        lint(&info, LintOptions { strict })
            .into_iter()
            .map(|d| format!("{}: {}", d.code.unwrap(), d.message))
            .collect()
    }

    #[test]
    fn clean_program_has_no_warnings() {
        let source = "/// Doubles\nfn f$0(v$0 int) -> int { ret v$0 * 2; }\nmain { int v$0 = f$0(1); print(v$0); }";
        assert!(warnings(source, false).is_empty());
    }

    #[test]
    fn reports_unused_uncalled_and_undocumented() {
        let source = "fn f$0(v$0 int) { }\nfn f$1() -> int { ret f$1(); }\nmain { int v$0 = 1; int c$0 = 2; print(c$0); }";
        assert_eq!(
            warnings(source, false),
            vec![
                "uncalled: f$0 is never called",
                "undocumented: f$0 has no documentation",
                "unused: parameter v$0 is never used",
                "uncalled: f$1 is never called",
                "undocumented: f$1 has no documentation",
                "unused: v$0 is never read",
            ]
        );
    }

    #[test]
    fn reports_numbering_gaps() {
        let source = "/// a\nfn f$0() { }\n/// b\nfn f$3() { f$0(); }\nmain { int v$0 = 1; int v$4 = v$0; int c$1 = v$4; print(c$1); f$3(); }";
        assert_eq!(
            warnings(source, false),
            vec![
                "numbering: function numbers are not contiguous: missing f$1, f$2",
                "numbering: variable numbers in main are not contiguous: missing v$1, v$2, v$3",
                "numbering: constant numbers in main are not contiguous: missing c$0",
            ]
        );
    }

    #[test]
    fn huge_entity_numbers_are_cheap() {
        let source = "main { int v$4294967295 = 1; print(v$4294967295); }";
        assert_eq!(
            warnings(source, false),
            vec!["numbering: variable numbers in main are not contiguous: missing v$0, v$1, v$2, v$3, v$4, and 4294967290 more"]
        );
    }

    #[test]
    fn strict_mode_requires_documented_locals() {
        let source = "main {\n/// counted\nint v$0 = 1; int v$1 = v$0; print(v$1); }";
        assert_eq!(
            warnings(source, true),
            vec!["undocumented: v$1 in main has no documentation"]
        );
    }
}
