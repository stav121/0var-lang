# 0var-lang

[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](https://github.com/stav121/0var-lang/blob/main/LICENSE-MIT)
[![Build Status](https://img.shields.io/github/actions/workflow/status/stav121/0var-lang/ci.yml?branch=main)](https://github.com/stav121/0var-lang/actions)
[![GitHub release](https://img.shields.io/github/v/release/stav121/0var-lang)](https://github.com/stav121/0var-lang/releases)
[![GitHub issues](https://img.shields.io/github/issues/stav121/0var-lang)](https://github.com/stav121/0var-lang/issues)
[![GitHub stars](https://img.shields.io/github/stars/stav121/0var-lang?style=social)](https://github.com/stav121/0var-lang/stargazers)

0var is a small, statically typed programming language with no names. Variables, constants and functions are numbered entities (`v$0`, `c$0`, `f$0`), and `///` comments and `describe` statements record what each number means. This repository contains the compiler, a stack-based virtual machine, a bytecode file format and the developer tools, all behind one command, `zvar`. The language is called 0var; the Rust crate is `zvar-lang` and the command is `zvar`, because Cargo package names cannot start with a digit.

## Example

```
/// Returns the v$0-th Fibonacci number.
fn f$0(v$0 int) -> int {
    if (v$0 <= 1) {
        ret v$0;
    }
    ret f$0(v$0 - 1) + f$0(v$0 - 2);
}

main {
    int v$0 = 0;
    while (v$0 < 10) {
        print(f$0(v$0));
        v$0 += 1;
    }
}
```

```
$ zvar run fib.0var
0
1
1
2
3
5
8
13
21
34
```

## Features

- Types `int` (64-bit), `str` (UTF-8), `bool` and arrays of them (`int[]`, `str[][]`), checked at compile time with no implicit conversions.
- Arithmetic including `%` and unary minus, comparisons, short-circuit `&&` and `||`, compound assignment (`+=`, `-=`, `*=`, `/=`, `%=`).
- `if`, `else if`, `else`, `while`, `break` and `continue`, with a scope per block.
- Functions with parameters and return values; recursion works because every call gets its own frame.
- Built-ins `print`, `read`, `len`, `push`, `int` and `str`.
- Documentation attached to entities with `///` and `describe`, shown by `zvar info` and `zvar doc`.
- Compile errors with file, line, column, a source excerpt and a help line; each phase (lexing, parsing, checking) reports all of its errors before stopping.
- Runtime errors that name the function and position (division by zero, overflow, index out of range, call depth).
- Bytecode files (`.zbc`) that run without the source, a disassembler and an instruction trace.
- Formatter, linter, renumbering tool and a REPL that keeps variables and functions between inputs.

## Quick start

```sh
cargo build --release
target/release/zvar run examples/hello.0var
target/release/zvar repl
```

`cargo install --path .` installs `zvar` into `~/.cargo/bin`. [Getting started](docs/getting-started.md) walks through a first program and a REPL session.

## Commands

| Command | Purpose |
|---|---|
| `zvar run FILE` | Compile and run a `.0var`/`.zvar` source file, or run a `.zbc` file. Options `--disasm`, `--trace`. |
| `zvar compile FILE` | Write bytecode to a `.zbc` file (`-o` chooses the path). |
| `zvar check FILE...` | Report compile errors without running. |
| `zvar lint FILE...` | Warn about unused, uncalled and undocumented entities and numbering gaps. |
| `zvar info FILE` | List every entity with its role, type and documentation. |
| `zvar doc FILE` | Write the same information as Markdown. |
| `zvar fmt FILE...` | Format source files (`--check`, `--write`). |
| `zvar renumber FILE` | Close gaps in entity numbers (`--write`). |
| `zvar repl` | Start an interactive session. |

The [command-line reference](docs/cli.md) lists every option with real output.

## Documentation

- [Documentation index](docs/README.md)
- [Getting started](docs/getting-started.md)
- [Language guide](docs/language-guide.md)
- [Language reference](docs/language-reference.md)
- [Command-line reference](docs/cli.md)
- [Internals](docs/internals.md), for contributors
- [Examples](examples/README.md), each with its expected output
- [Changelog](CHANGELOG.md)

## Limitations

- No floating-point numbers. `int` is a 64-bit signed integer, and overflow is a runtime error.
- No user-defined types, modules, imports or closures.
- Arrays have value semantics: assignment and argument passing copy them, and `push` returns a new array instead of changing its argument.
- Strings are immutable; build new strings with `+`.
- Input is line-based (`read()`), and output goes to standard output only.

## Project layout

```
src/
  main.rs, cli.rs     command-line interface
  lib.rs              library API (compile, run)
  lexer/              tokens and spans
  parser/             AST and recursive descent parser
  sema.rs             name resolution and type checking
  codegen/            bytecode generation, instruction set, .zbc format
  vm/                 stack virtual machine
  tools/              fmt, lint, doc, info, renumber
  repl.rs             interactive session
tests/                integration tests (examples, CLI, regressions)
examples/             sample programs with expected output
docs/                 documentation
```

## Development

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## License

This project is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or http://www.apache.org/licenses/LICENSE-2.0)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

## Author

Stavros Grigoriou (stav121)
