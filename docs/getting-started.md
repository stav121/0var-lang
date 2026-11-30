# Getting started

This page takes you from a fresh clone to a running 0var program and a REPL session. It assumes a Rust toolchain with Cargo is installed.

## Build and install

Build an optimized binary from the repository root:

```sh
git clone https://github.com/stav121/0var-lang.git
cd 0var-lang
cargo build --release
```

The binary is `target/release/zvar`. Check that it runs:

```sh
$ target/release/zvar --version
zvar 0.1.0
```

To put `zvar` on your `PATH` (in `~/.cargo/bin`), install it from the checkout:

```sh
cargo install --path .
```

The rest of the documentation writes `zvar` for the command. During development, `cargo run -- <arguments>` builds and runs the debug binary in one step, for example `cargo run -- run examples/hello.0var`.

A note on names: the language is called 0var, the Rust crate is `zvar-lang` and the command is `zvar`, because Cargo package names cannot start with a digit.

## A first program

Source files use the `.0var` extension (`.zvar` is also accepted). Save this as `hello.0var`:

```
/// Prints a greeting and a small product.
main {
    print("Hello, 0var");
    int v$0 = 6;
    int v$1 = 7;
    print(v$0 * v$1);
}
```

Every program has exactly one `main` block, where execution starts. `int v$0 = 6;` declares variable number 0 with type `int`. There are no identifiers to choose: the `///` comment above `main` is where you write what the program does, and the same kind of comment can describe each variable.

## Run it

```sh
$ zvar run hello.0var
Hello, 0var
42
```

`zvar run` compiles the file and executes it. If the program has a mistake, nothing runs and the errors are reported with their positions. With this `broken.0var`:

```
main {
    int v$0 = "six";
    print(v$1);
}
```

```
$ zvar run broken.0var
error: type mismatch: expected int, found str
 --> broken.0var:2:15
  |
2 |     int v$0 = "six";
  |               ^^^^^
  = help: convert with int(...)

error: v$1 is not declared in this scope
 --> broken.0var:3:11
  |
3 |     print(v$1);
  |           ^^^
  = help: declare it first, for example 'int v$1 = 0;'

2 errors in broken.0var
```

The exit status is 1 whenever compilation or execution fails.

## Check it without running

`zvar check` runs the whole front end (parsing and type checking) and prints `ok` for each file that would compile:

```sh
$ zvar check hello.0var
ok: hello.0var
```

Two other commands are useful from the start:

- `zvar fmt --write hello.0var` formats the file in place.
- `zvar lint hello.0var` warns about unused variables, functions that are never called, functions without documentation and gaps in the numbering.

## The REPL in two minutes

`zvar repl` starts an interactive session. Statements end with `;`. An input without a trailing `;` or `}` is treated as an expression and its value is printed. Variables and functions stay defined for the rest of the session.

```
$ zvar repl
0var 0.1.0 REPL. Type :help for help, :quit to leave.
0var> int v$0 = 6;
0var> v$0 * 7
42
0var> fn f$0(v$0 int) -> int { ret v$0 * v$0; }
defined f$0
0var> f$0(v$0) + 1
37
0var> str v$1 = "abc";
0var> :vars
int v$0 = 6
str v$1 = "abc"
0var> v$0 = "x";
error: type mismatch: expected int, found str
 --> <repl>:2:7
  |
2 | v$0 = "x";
  |       ^^^
  = help: convert with int(...)
0var> :quit
```

An input with an unclosed `{`, `(` or `[` continues on the next line, shown by the `....>` prompt. An input that fails to compile or stops with a runtime error leaves the session as it was. Type `:help` for the list of commands; `:quit`, `exit` or Ctrl-D leaves.

## Next steps

- [Language guide](language-guide.md): the language, step by step.
- [Command-line reference](cli.md): every command and flag.
- [examples/](../examples/README.md): complete programs with their expected output.
