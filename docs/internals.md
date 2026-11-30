# Internals

This page is for contributors. It describes how `zvar` turns source text into bytecode and runs it, where each part lives, and how to verify a change.

## Pipeline

```
source text
  -> lexer      tokens with spans; all lexical errors collected
  -> parser     AST; syntax errors collected with statement-level recovery
  -> sema       entities resolved to slots, types checked; ProgramInfo for the tools
  -> codegen    bytecode Program (instructions, spans, function table)
  -> vm         executes main; or file::encode writes a .zbc file
```

Each stage runs only if the previous one reported no errors. The library functions in `src/lib.rs` run the stages:

| Function | Does |
|---|---|
| `analyze(source)` | Lexer, parser and sema. Returns the annotated AST and `ProgramInfo`. |
| `analyze_with(source, options)` | Same, with entities predeclared in `main` (used by the REPL). |
| `compile(source)` | `analyze` and code generation. Returns a `codegen::Program`. |
| `run_program(program, input)` | Runs a program with the given standard input and returns what it printed. |
| `run_source(source, input)` | `compile` and `run_program`. |

```rust
let program = zvar_lang::compile("main { print(6 * 7); }").unwrap();
let output = zvar_lang::run_program(program, "").unwrap();
assert_eq!(output, "42\n");
```

Errors are `ZvarError` values (`src/error.rs`). A compile error carries every `Diagnostic` found; `diagnostics::render_all` prints them with source excerpts.

## Module map

| Path | Responsibility |
|---|---|
| `src/main.rs` | Binary entry point: parses arguments and exits with the status from `cli::run`. |
| `src/cli.rs` | clap definitions of all commands and flags, file extension checks, exit statuses, color setting. |
| `src/lib.rs` | Library API (above). Crate name `zvar_lang`. |
| `src/lexer/mod.rs`, `token.rs` | Characters to tokens with spans. Newlines are whitespace. Comments are kept as tokens so the formatter can reproduce them. Reports every lexical error and keeps going. |
| `src/parser/mod.rs`, `ast.rs` | Recursive descent parser, one function per precedence level. On a syntax error it records the error, skips to the end of the statement (or the next item at top level) and continues. |
| `src/sema.rs` | Name resolution and type checking. Gives each function its own numbering and slots, opens a scope for every block, checks types, arity, returns, `break`/`continue` placement and constant assignment. Continues after errors, using an `Unknown` type to avoid follow-up errors. Produces `ProgramInfo` (per-entity role, type, documentation, references, read counts). |
| `src/types/` | Static types (`int`, `str`, `bool`, arrays, `Void`, `Unknown`) and entity kinds. |
| `src/codegen/mod.rs` | Analyzed AST to instructions. Back-patches jumps for `if`, `while`, `break`, `continue`, `&&` and `\|\|`. |
| `src/codegen/instruction.rs` | `Instruction`, `FunctionCode`, `Program`, `Program::validate` and the disassembler. |
| `src/codegen/file.rs` | `.zbc` encoder and decoder. |
| `src/vm/mod.rs` | Stack virtual machine, call frames, limits, tracing. |
| `src/value.rs` | Runtime values (`Int`, `Str`, `Bool`, `Array`) and their printed forms. |
| `src/diagnostics.rs`, `src/span.rs` | Errors and warnings with positions, rendering with excerpts and colors. |
| `src/tools/` | `fmt.rs`, `lint.rs`, `doc.rs`, `info.rs`, `renumber.rs`: the developer commands, built on `analyze` or on the token stream. |
| `src/repl.rs` | REPL session: keeps entities and their values between inputs. |

The formatter works on tokens rather than the AST so that comments and blank lines survive; it parses the tokens first and refuses input with syntax errors. `renumber` uses the reference spans recorded by sema and replaces only entity tokens.

## Slots and call frames

Sema assigns every parameter, declaration and compiler temporary of a function a slot number, starting at 0 in each function:

- parameters take slots `0..arity`, in order;
- each declaration then takes the next slot in source order. Two declarations of `v$1` in sibling blocks get two different slots;
- code generation adds temporaries named `tmpN` where it needs them, for example to evaluate the index of a compound index assignment (`v$0[i] += 1`) only once.

`FunctionCode::locals` lists the name of each slot, which is how the disassembler and runtime errors show entity names.

The VM keeps one vector of locals for all frames and one shared operand stack. A frame records the function index, the return address and `base`, the position of the function's slot 0 in the locals vector. `CALL f` pops the arguments, appends them at the end of the locals vector as the new frame's slots `0..arity`, fills the remaining slots, pushes the frame and jumps to the entry. `RETURN` and `RETURN_VALUE` truncate the locals vector back to `base`, pop the frame and continue at the return address; `RETURN_VALUE` leaves the result on the operand stack. Because every call gets fresh slots, recursion and nested calls do not overwrite each other's variables.

When `main` returns, the VM returns `main`'s slots to the caller. The REPL uses this: it compiles each input with earlier entities predeclared as `main`'s first slots, passes their current values in, and keeps the values that come back.

Arrays are stored as `Rc<Vec<Value>>` (`src/value.rs`). Loading, passing and indexing an array copies only the reference; a write (`SET_INDEX`, `ARRAY_PUSH`, `+`) calls `Rc::make_mut`, which copies the elements only when another variable still shares them. The language keeps value semantics.

Limits (`vm::Limits`): 10,000 frames and 1,048,576 operand stack values. The parser also limits nesting (64 levels of blocks, parentheses and unary operators together, `parser::MAX_NESTING`) and expression height (512, `parser::MAX_EXPR_HEIGHT`) so that the recursive compiler passes stay within the native stack. The VM checks every slot, index, jump and stack access, so damaged bytecode produces an error, not a panic.

## Instruction set

Stack effects are written `before -> after`, top of stack on the right. The opcode is the byte used in `.zbc` files.

| Opcode | Instruction | Operands | Stack effect | Notes |
|---|---|---|---|---|
| 0 | `PUSH v` | value | `-> v` | |
| 1 | `POP` | | `v ->` | Discards an expression statement's value. |
| 2 | `LOAD s` | slot u32 | `-> local[s]` | |
| 3 | `STORE s` | slot u32 | `v ->` | Stores into `local[s]`. |
| 4 | `ADD` | | `a b -> a+b` | int addition, string or array concatenation. |
| 5 | `SUB` | | `a b -> a-b` | |
| 6 | `MUL` | | `a b -> a*b` | |
| 7 | `DIV` | | `a b -> a/b` | Truncates toward zero. |
| 8 | `MOD` | | `a b -> a%b` | Sign follows `a`. |
| 9 | `NEG` | | `a -> -a` | |
| 10 | `NOT` | | `a -> !a` | |
| 11 | `EQ` | | `a b -> a==b` | |
| 12 | `NE` | | `a b -> a!=b` | |
| 13 | `LT` | | `a b -> a<b` | |
| 14 | `GT` | | `a b -> a>b` | |
| 15 | `LE` | | `a b -> a<=b` | |
| 16 | `GE` | | `a b -> a>=b` | |
| 17 | `MAKE_ARRAY n` | count u32 | `x1 .. xn -> [x1, .., xn]` | |
| 18 | `INDEX` | | `container index -> element` | Arrays and strings. |
| 19 | `SET_INDEX s d` | slot u32, depth u32 | `i1 .. id value ->` | Sets `local[s][i1]..[id] = value`. |
| 20 | `JUMP t` | target u32 | | Continues at instruction `t`. |
| 21 | `JUMP_IF_FALSE t` | target u32 | `cond ->` | Jumps if `cond` is false. |
| 22 | `CALL f` | function index u32 | `arg1 .. argn -> result?` | Pushes a frame; the result appears after the callee returns a value. |
| 23 | `RETURN` | | | Returns without a value. |
| 24 | `RETURN_VALUE` | | `v ->` in the callee, `-> v` in the caller | |
| 25 | `PRINT` | | `v ->` | Writes `v` and a newline. |
| 26 | `READ` | | `-> line` | Reads one line of input. |
| 27 | `LEN` | | `v -> length` | |
| 28 | `ARRAY_PUSH` | | `array x -> array'` | |
| 29 | `TO_INT` | | `v -> int` | |
| 30 | `TO_STR` | | `v -> str` | |
| 31 | `TAKE s` | slot u32 | `-> local[s]` | Moves the value out and leaves a placeholder in the slot. |

`TAKE` is emitted for `v = push(v, x)`, `v = v + x` and `v op= x` when `x` does not read `v`. The old value is about to be overwritten, so moving it avoids a copy; together with copy-on-write arrays this makes growing a string or an array in a loop cheap.

`describe` and `///` comments generate no instructions.

## The .zbc file format

All integers are little-endian. Version 1 (`FORMAT_VERSION` in `src/codegen/file.rs`):

| Field | Encoding |
|---|---|
| magic | 4 bytes, `ZVBC` |
| version | u16 |
| main | u32, index of `main` in the function table |
| functions | u32 count, then per function: name `str`, entry u32, arity u32, locals u32 count followed by one `str` per slot |
| code | u32 count, then per instruction: opcode u8 followed by its operands |
| lines | u32 count (equal to the code count), then per instruction: line u32, column u32 |

A `str` is a u32 byte length followed by UTF-8 bytes. A value (the operand of `PUSH`) is a tag byte followed by its data: 0 = int (i64), 1 = str (`str`), 2 = bool (u8), 3 = array (u32 count, then the values).

The decoder rejects a wrong magic number, another version, truncated data and trailing bytes, and then runs `Program::validate` (jump targets, function indices, entry points, slot counts). The file keeps line and column numbers but not the source text, so runtime errors from a `.zbc` file are printed as `runtime error in f$0 at 2:9: ...` without an excerpt.

Bump `FORMAT_VERSION` whenever an existing opcode, operand or value encoding changes.

## Adding a built-in function

A built-in such as `len` passes through every stage. To add one, touch these files:

1. `src/lexer/token.rs`: add a `TokenKind` variant, map the keyword in the word-to-token match, and add its text to the token's display.
2. `src/parser/ast.rs`: add a `Builtin` variant and its name.
3. `src/parser/mod.rs`: accept the token in `primary` and map it to the `Builtin`.
4. `src/sema.rs`: add the argument count and the type rules (argument types and result type) with clear error messages.
5. `src/codegen/instruction.rs`: add an `Instruction` variant with its stack effect in the doc comment, and its disassembly text.
6. `src/codegen/mod.rs`: emit the instruction for the new `Builtin`.
7. `src/codegen/file.rs`: give the instruction a new opcode in both the encoder and the decoder. A new opcode does not change existing files, so the format version can stay.
8. `src/vm/mod.rs`: execute the instruction, returning runtime errors through `fail`.
9. `src/tools/fmt.rs`: add the token to the list that is written without a space before `(`.
10. Tests in the touched modules, and the documentation: the built-ins table in [language-reference.md](language-reference.md#built-in-functions), the instruction table on this page, and `.internal/knowledge/language.md`.

## Tests

- Unit tests sit in a `#[cfg(test)]` module at the end of each source file: lexer, parser, sema, codegen, the `.zbc` format, the VM, each tool, the REPL and the CLI definition.
- `tests/examples.rs` runs every program under `examples/` and compares its output with the `.out` file next to it, using the `.in` file as standard input when there is one. It also checks that every example is formatted, that formatting is idempotent and keeps behavior, that renumbering keeps behavior, that compiling to `.zbc` and running the file gives the same output, and that `info` and `doc` accept every example.
- `tests/cli.rs` runs the `zvar` binary end to end: output, exit statuses, standard input, `.zbc` files, `fmt`, `lint`, `info`, `doc` and `renumber`.
- `tests/regressions.rs` covers the defects fixed in the redesign, one test per issue.

To add an example, put `name.0var` (or `.zvar`) in `examples/` with `name.out` holding its exact output, and `name.in` if it reads input. Run `zvar fmt --write` on it, because the test suite requires examples to be formatted.

## Verifying a change

Run these from the repository root. CI (`.github/workflows/ci.yml`) runs the format and clippy checks on Linux, and the build and tests on Linux, macOS and Windows.

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```
