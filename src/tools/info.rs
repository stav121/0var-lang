//! `zvar info`: plain-text summary of every entity.

use super::doc::{role, signature};
use crate::sema::ProgramInfo;

/// One block per function, listing its entities with role, type and
/// description. With `docs_only`, entities without documentation are left out.
pub fn report(info: &ProgramInfo, docs_only: bool) -> String {
    let mut out = String::new();
    let mut order: Vec<usize> = (0..info.functions.len())
        .filter(|&i| i != info.main)
        .collect();
    order.push(info.main);

    for index in order {
        let f = &info.functions[index];
        out.push_str(&format!("{}  (line {})\n", signature(f), f.span.line));
        if let Some(doc) = &f.doc {
            for line in doc.lines() {
                out.push_str(&format!("    {}\n", line));
            }
        }
        let width = f.locals.iter().map(|l| l.name().len()).max().unwrap_or(0);
        for local in &f.locals {
            if docs_only && local.doc.is_none() {
                continue;
            }
            let doc = local.doc.as_deref().unwrap_or("").replace('\n', " / ");
            let line = format!(
                "    {:<width$}  {:<17} {:<8} {}",
                local.name(),
                role(local),
                local.ty.to_string(),
                doc,
                width = width
            );
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_functions_then_main_with_locals() {
        let source = "main {\n/// total\nint v$0 = f$0(1);\nprint(v$0); }\n/// Identity\nfn f$0(v$0 int) -> int { ret v$0; }";
        let (_, info) = crate::analyze(source).unwrap();
        let text = report(&info, false);
        let expected = "\
f$0(v$0 int) -> int  (line 6)
    Identity
    v$0  parameter         int

main  (line 1)
    v$0  variable          int      total

";
        assert_eq!(text, expected);
        assert!(!report(&info, true).contains("parameter"));
    }
}
