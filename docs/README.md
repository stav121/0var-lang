# 0var documentation

0var is a small, statically typed programming language in which nothing has a name: variables, constants and functions are numbered (`v$0`, `c$0`, `f$0`) and documentation comments say what each number means. The `zvar` command compiles 0var to bytecode, runs it on a stack virtual machine, and provides a formatter, a linter, documentation tools and a REPL.

| Page | Contents |
|---|---|
| [Getting started](getting-started.md) | Build and install `zvar`, write and run a first program, check it, try the REPL. |
| [Language guide](language-guide.md) | Tutorial: entities, types, operators, strings, control flow, functions, arrays, input, documentation, scopes and common errors. |
| [Language reference](language-reference.md) | Lexical rules, EBNF grammar, precedence, type rules, statements, built-ins, program structure, runtime errors and limits. |
| [Command-line reference](cli.md) | Every `zvar` command and flag with real output, exit codes and color settings. |
| [Internals](internals.md) | For contributors: compiler pipeline, module map, call frames, instruction set, `.zbc` format, adding a built-in, tests. |

Example programs with their expected output are in [examples/](../examples/README.md).

The language is called 0var. The Rust crate is `zvar-lang` and the command is `zvar`, because Cargo package names cannot start with a digit.
