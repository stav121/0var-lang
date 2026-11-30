//! Regression tests for the defects recorded before the compiler redesign
//! (known issues KI-001 to KI-026), plus end-to-end checks of compile errors.

use zvar_lang::{compile, run_source, ZvarError};

fn output(source: &str) -> String {
    match run_source(source, "") {
        Ok(out) => out,
        Err(e) => panic!("program failed: {}\n{}", e, source),
    }
}

fn compile_errors(source: &str) -> Vec<String> {
    match compile(source) {
        Ok(_) => panic!("expected compile errors:\n{}", source),
        Err(e) => e.diagnostics().iter().map(|d| d.to_string()).collect(),
    }
}

#[test]
fn ki_002_arguments_reach_parameters_in_any_function() {
    let src = "fn f$0(v$0 int) -> int { ret v$0; }
               fn f$1(v$1 int) -> int { ret v$1 * 10; }
               main { print(f$1(7)); print(f$0(1)); }";
    assert_eq!(output(src), "70\n1\n");
}

#[test]
fn ki_003_recursive_calls_do_not_overwrite_locals() {
    let src = "fn f$0(v$0 int) -> int {
                   int v$1 = v$0 * 2;
                   if (v$0 > 0) { int v$2 = f$0(v$0 - 1); }
                   ret v$1;
               }
               main { int v$0 = 100; print(f$0(3)); print(v$0); }";
    assert_eq!(output(src), "6\n100\n");
}

#[test]
fn ki_004_errors_have_real_positions() {
    let errors = compile_errors("main {\n    int v$0 = 1;\n    v$0 = \"x\";\n}");
    assert_eq!(
        errors,
        vec!["error: type mismatch: expected int, found str at 3:11"]
    );
}

#[test]
fn ki_005_newlines_are_allowed_anywhere() {
    let src = "main {\n  int v$0 =\n    1 +\n    2;\n  if (v$0 > 2) {\n    print(v$0);\n  }\n  else {\n    print(0);\n  }\n}";
    assert_eq!(output(src), "3\n");
}

#[test]
fn ki_006_non_ascii_text_works() {
    assert_eq!(
        output("main { print(\"καλημέρα, café\"); }"),
        "καλημέρα, café\n"
    );
}

#[test]
fn ki_007_escapes_are_decoded() {
    assert_eq!(
        output(r#"main { print("a\tb\n\"c\"\\"); }"#),
        "a\tb\n\"c\"\\\n"
    );
}

#[test]
fn ki_008_doc_comment_keeps_first_character() {
    let (_, info) = zvar_lang::analyze("///Hello\nfn f$0() { }\nmain { f$0(); }").unwrap();
    assert_eq!(info.functions[0].doc.as_deref(), Some("Hello"));
}

#[test]
fn ki_009_type_errors_are_compile_errors() {
    let errors = compile_errors("main { int v$0 = true; print(v$9); bool v$1 = 1 + \"a\"; }");
    assert_eq!(errors.len(), 3, "{:?}", errors);
}

#[test]
fn ki_010_runtime_errors_name_the_function_and_position() {
    let err = run_source(
        "fn f$3(v$0 int) -> int {\n  ret 10 / v$0;\n}\nmain { print(f$3(0)); }",
        "",
    )
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        "runtime error in f$3 at 2:7: division by zero"
    );
}

#[test]
fn ki_011_locals_are_kept_for_tools() {
    let (_, info) = zvar_lang::analyze("main {\n/// count\nint v$0 = 1;\nprint(v$0);\n}").unwrap();
    assert_eq!(info.main_info().locals[0].doc.as_deref(), Some("count"));
}

#[test]
fn ki_013_describe_of_unknown_entity_is_an_error() {
    let errors = compile_errors("main { describe(v$3, \"x\"); }");
    assert!(
        errors[0].contains("describe: v$3 is not declared"),
        "{:?}",
        errors
    );
}

#[test]
fn ki_014_logical_operators_short_circuit() {
    let src =
        "main { int v$0 = 0; print(v$0 != 0 && 10 / v$0 > 1); print(v$0 == 0 || 1 / v$0 == 1); }";
    assert_eq!(output(src), "false\ntrue\n");
}

#[test]
fn ki_015_negative_numbers() {
    assert_eq!(
        output("main { int v$0 = -5; print(-v$0 - -3); print(-(2 * 3)); }"),
        "8\n-6\n"
    );
}

#[test]
fn ki_016_void_functions_do_not_consume_caller_values() {
    let src = "fn f$0() { ret; } fn f$1() -> int { f$0(); ret 1; } main { int v$0 = 5; print(v$0 + f$1()); }";
    assert_eq!(output(src), "6\n");
}

#[test]
fn ki_017_only_one_main_block() {
    let errors = compile_errors("main { } main { }");
    assert!(errors[0].contains("only one main block"));
}

#[test]
fn ki_025_if_blocks_have_their_own_scope() {
    let src = "main { if (true) { int v$1 = 1; print(v$1); } else { int v$1 = 2; print(v$1); } }";
    assert_eq!(output(src), "1\n");
}

#[test]
fn ki_026_same_number_in_different_functions_is_independent() {
    let src = "fn f$0() -> int { int v$0 = 1; ret v$0; }
               main { int v$0 = 50; int v$1 = f$0(); print(v$0 + v$1); }";
    assert_eq!(output(src), "51\n");
}

#[test]
fn deep_recursion_is_limited_without_crashing() {
    let err = run_source(
        "fn f$0(v$0 int) -> int { ret f$0(v$0 + 1); } main { print(f$0(0)); }",
        "",
    )
    .unwrap_err();
    assert!(matches!(err, ZvarError::Runtime { .. }));
    assert!(err.to_string().contains("call depth limit"));
}

#[test]
fn moderately_deep_recursion_works() {
    let src = "fn f$0(v$0 int) -> int { if (v$0 == 0) { ret 0; } ret 1 + f$0(v$0 - 1); } main { print(f$0(5000)); }";
    assert_eq!(output(src), "5000\n");
}

#[test]
fn compile_errors_are_reported_together_and_in_order() {
    let source = "fn f$0(v$0 int) -> int {\n  if (v$0 > 0) { ret 1; }\n}\nmain {\n  print(f$0(\"x\"));\n  c$0 = 1;\n  while (1) { }\n  break;\n}";
    let errors = compile_errors(source);
    assert_eq!(
        errors,
        vec![
            "error: f$0 can reach the end without returning an int at 3:1",
            "error: argument 1 of f$0 must be int, found str at 5:13",
            "error: c$0 is not declared in this scope at 6:3",
            "error: while condition must be bool, found int at 7:10",
            "error: 'break' can only be used inside a while loop at 8:3",
        ]
    );
}

#[test]
fn parse_errors_recover_per_statement() {
    let errors = compile_errors("main {\n  int v$0 = ;\n  print(1)\n  int v$1 = 2;\n}");
    assert_eq!(
        errors,
        vec![
            "error: expected an expression, found ; at 2:13",
            "error: expected ';' after this, found int at 3:10",
        ]
    );
}

#[test]
fn programs_at_the_nesting_limits_compile_run_and_format() {
    use zvar_lang::tools;
    let parens = format!("{}1{}", "(".repeat(30), ")".repeat(30));
    let sum = format!("1{}", " + 1".repeat(500));
    let mut source = String::from("main {\n");
    source += &"if (true) {\n".repeat(30);
    source += &format!(
        "print({});\nprint({});\nprint(-{});\n",
        parens,
        sum,
        "-".repeat(30) + "1"
    );
    source += &"}\n".repeat(30);
    source += "}\n";
    assert_eq!(output(&source), "1\n501\n-1\n");
    let formatted = tools::fmt::format_source(&source).unwrap();
    assert_eq!(output(&formatted), "1\n501\n-1\n");
    tools::renumber::renumber(&source).unwrap();
}

#[test]
fn programs_past_the_limits_get_errors_not_crashes() {
    let parens = format!(
        "main {{ print({}1{}); }}",
        "(".repeat(1000),
        ")".repeat(1000)
    );
    assert!(compile_errors(&parens)[0].contains("nested too deeply"));
    let sum = format!("main {{ print(1{}); }}", " + 1".repeat(5000));
    assert!(compile_errors(&sum)[0].contains("expression is too long"));
    let unary = format!("main {{ print({}true); }}", "!".repeat(5000));
    assert!(compile_errors(&unary)[0].contains("nested too deeply"));
    let blocks = format!(
        "main {{ {} {} }}",
        "while (true) {".repeat(1000),
        "}".repeat(1000)
    );
    assert!(compile_errors(&blocks)[0].contains("nested too deeply"));
}
