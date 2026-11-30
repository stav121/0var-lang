# Changelog

All notable changes to this project are recorded in this file. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

The compiler, virtual machine and tools were rewritten. Programs that relied on the old behavior of conditions or `describe` may need small changes (see "Changed").

### Added

- `while` loops with `break` and `continue`.
- Compound assignment: `+=`, `-=`, `*=`, `/=`, `%=`, also on array elements.
- Unary minus and the remainder operator `%`.
- Arrays: `T[]` types (nested arrays allowed), literals, indexing, element assignment, concatenation with `+` and element-wise `==`.
- Built-in functions `read`, `len`, `push`, `int` and `str`.
- `else if` chains.
- A type checker that runs before code generation: declared types, operator operands, function existence, argument count and types, return values on every path, `break`/`continue` placement and assignments to constants are checked at compile time.
- Multiple diagnostics per run, each with file, line, column, a source excerpt and a help line. The parser recovers after a syntax error and continues.
- Bytecode files: `zvar compile` writes a `.zbc` file and `zvar run` executes it.
- New commands: `zvar fmt`, `zvar lint`, `zvar doc`, `zvar renumber`. `zvar info` now lists every parameter, variable and constant with its role, type and documentation.
- A REPL that keeps variables, constants and functions between inputs, prints the value of expressions, accepts multi-line input and has the commands `:help`, `:vars`, `:funcs`, `:reset` and `:quit`.
- A limit of 10,000 nested calls and of 1,048,576 operand stack values, reported as runtime errors.
- Compile-time limits on nesting (64 levels) and expression length (512 levels), reported as errors instead of crashing the compiler.
- Source files may start with a UTF-8 byte order mark and use `\r` line endings.
- Integration tests that run every example and compare its output with the `.out` file next to it.
- Documentation in `docs/`.

### Fixed

- Function arguments reach the right parameters in every function, and recursion works: each call now has its own frame for its parameters and locals.
- Errors report real line and column positions instead of `1:1`.
- Newlines inside statements, argument lists and before `else` are accepted.
- Non-ASCII text in strings and comments no longer crashes the lexer.
- Escape sequences in strings are decoded (`"a\nb"` prints two lines).
- A doc comment written without a space (`///Text`) keeps its first character.
- `&&` and `||` short-circuit.
- `if`, `else` and `while` bodies have their own scope.
- `ret;` without a value no longer takes a value from the caller's stack.
- A second `main` block is an error instead of replacing the first.
- `zvar compile --output` writes the file.
- `zvar check`, `lint` and `fmt` continue with the remaining files after one cannot be read.

### Changed

- Conditions of `if` and `while` must be `bool`, checked at compile time. There is no conversion from other types.
- `describe` is handled at compile time only and generates no code. The entity it describes must be declared and visible.
- `zvar run --debug` is now `zvar run --trace` and traces every executed instruction to standard error. `--debug` remains as an alias.
- `--no-color` and the `NO_COLOR` environment variable now turn off colored diagnostics.
- Runtime error messages name the function and the source position, and refer to entities by their `v$N`/`c$N` names.

## [0.1.0] - 2025-07-21

Initial release.

### Added

- Numbered entities instead of names: variables `v$N`, constants `c$N`, functions `f$N`.
- Types `int`, `str` and `bool`; arithmetic, comparison and logical operators.
- Functions with parameters and return values, a `main` block, `if`/`else`, `ret` and `print`.
- Documentation with `///` comments and `describe`.
- Compiler to bytecode for a stack-based virtual machine.
- Commands `zvar run`, `compile`, `check`, `info` and `repl`, with `--disasm` for bytecode output.
