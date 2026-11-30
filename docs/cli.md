# Command-line reference

`zvar` is one binary with subcommands. Every output on this page was produced by running the command shown.

```
$ zvar --help
Compiler and toolchain for 0var, a programming language without names

Usage: zvar [OPTIONS] <COMMAND>

Commands:
  run       Compile and run a program (.0var/.zvar source or .zbc bytecode)
  compile   Compile a program to a bytecode file
  check     Check programs for errors without running them
  lint      Report unused, uncalled and undocumented entities and numbering gaps
  info      List every entity with its role, type and documentation
  doc       Write a Markdown reference of every entity
  fmt       Format source files
  renumber  Renumber entities to close gaps (f$0.., and v$0../c$0.. per function)
  repl      Start an interactive session
  help      Print this message or the help of the given subcommand(s)

Options:
      --no-color  Disable colored diagnostics (the NO_COLOR environment variable also works)
  -h, --help      Print help
  -V, --version   Print version

Source files use the .0var or .zvar extension; compiled bytecode uses .zbc.
Documentation: docs/README.md in the repository.
```

`zvar <command> --help` prints the options of one command. Source files must end in `.0var` or `.zvar`; any other extension is rejected:

```
$ zvar run foo.txt
error: unsupported file extension '.txt' for foo.txt; expected .0var or .zvar
```

Program output goes to standard output. Diagnostics, warnings, traces and status lines such as `wrote ...` go to standard error.

The examples below use this file, `sq.0var`:

```
/// Returns the square of v$0.
fn f$0(v$0 int) -> int {
    ret v$0 * v$0;
}

main {
    int v$0 = f$0(7);
    print(v$0);
}
```

## run

```
zvar run [--disasm] [--trace] <FILE>
```

Compiles and runs a source file, or runs a compiled `.zbc` file. Standard input is available to `read()`.

```
$ zvar run sq.0var
49
```

| Option | Effect |
|---|---|
| `--disasm` | Print the bytecode to standard output before running. |
| `--trace` | Print every executed instruction and the operand stack (top first) to standard error. `--debug` is accepted as an alias. |

```
$ zvar run --disasm sq.0var
== f$0 (index 0, 1 param, 1 slot) ==
0000  LOAD 0                   ; v$0, line 3
0001  LOAD 0                   ; v$0, line 3
0002  MUL                      ; line 3
0003  RETURN_VALUE             ; line 3

== main (index 1, 0 params, 1 slot) ==
0004  PUSH 7                   ; line 7
0005  CALL 0                   ; f$0, line 7
0006  STORE 0                  ; v$0, line 7
0007  LOAD 0                   ; v$0, line 8
0008  PRINT                    ; line 8
0009  RETURN                   ; line 9

49
```

```
$ zvar run --trace sq.0var
[ main 0004] PUSH 7                   stack(top first): []
[ main 0005] CALL 0                   stack(top first): [7]
[  f$0 0000] LOAD 0                   stack(top first): []
[  f$0 0001] LOAD 0                   stack(top first): [7]
[  f$0 0002] MUL                      stack(top first): [7, 7]
[  f$0 0003] RETURN_VALUE             stack(top first): [49]
[ main 0006] STORE 0                  stack(top first): [49]
[ main 0007] LOAD 0                   stack(top first): []
[ main 0008] PRINT                    stack(top first): [49]
49
[ main 0009] RETURN                   stack(top first): []
```

Each trace line shows the current function, the instruction index, the instruction, and the stack before it runs.

A runtime error ends the program with exit status 1:

```
$ zvar run r1.0var
error: runtime error in f$0: division by zero
 --> r1.0var:2:9
  |
2 |     ret 100 / v$0;
  |         ^^^^^^^^^
```

## compile

```
zvar compile [-o OUTPUT] [--disasm] <FILE>
```

Compiles a source file to a bytecode file. Without `-o`, the output path is the input path with the extension `.zbc`.

```
$ zvar compile sq.0var
wrote sq.zbc (10 instructions, 2 functions)
$ zvar run sq.zbc
49
```

| Option | Effect |
|---|---|
| `-o`, `--output <OUTPUT>` | Write to this path. The directory must exist. |
| `--disasm` | Also print the bytecode, in the same format as `run --disasm`. |

A `.zbc` file keeps the line and column of every instruction, so runtime errors still name a position, but it does not contain the source text:

```
$ zvar compile r1.0var
wrote r1.zbc (8 instructions, 2 functions)
$ zvar run r1.zbc
error: runtime error in f$0 at 2:9: division by zero
```

A file that is not valid bytecode is rejected before it runs:

```
$ zvar run bad.zbc
error: invalid bytecode: not a 0var bytecode file (bad magic number)
```

The file layout is described in [internals](internals.md#the-zbc-file-format).

## check

```
zvar check <FILES>...
```

Parses and type-checks each file without running it. Prints `ok: FILE` to standard output for each file that compiles, and the errors for each file that does not. The exit status is 1 if any file has errors.

```
$ zvar check hello.0var fib.0var
ok: hello.0var
ok: fib.0var
```

```
$ zvar check e6.0var
error: expected ';' after this, found print
 --> e6.0var:2:15
  |
2 |     int v$0 = 1
  |               ^
  = help: every statement ends with ';'

error: expected an expression, found ;
 --> e6.0var:4:20
  |
4 |     int v$1 = (2 + ;
  |                    ^

2 errors in e6.0var
```

## lint

```
zvar lint [--strict] [-D] <FILES>...
```

Reports warnings about entities in programs that compile. Each warning has a code:

| Code | Warns about |
|---|---|
| `unused` | A variable, constant or parameter that is never read. |
| `uncalled` | A function that is never called from `main` or another function. Calls from the function to itself do not count. |
| `undocumented` | A function with no `///` comment and no `describe`. With `--strict`, also every parameter, variable and constant. |
| `numbering` | Gaps in function numbers, or in variable or constant numbers inside one function. `zvar renumber` closes them. |

| Option | Effect |
|---|---|
| `--strict` | Also require documentation on every parameter, variable and constant. |
| `-D`, `--deny-warnings` | Exit with status 1 if there are warnings. Without it, warnings alone leave the exit status at 0. |

With this `lintme.0var`:

```
fn f$0(v$0 int) -> int {
    ret 1;
}

fn f$2() {
    print("never called");
}

main {
    int v$0 = 1;
    int v$3 = 2;
    print(f$0(v$3));
}
```

```
$ zvar lint lintme.0var
warning[undocumented]: f$0 has no documentation
 --> lintme.0var:1:4
  |
1 | fn f$0(v$0 int) -> int {
  |    ^^^
  = help: add a /// comment above it or call describe(f$0, "...")

warning[numbering]: function numbers are not contiguous: missing f$1
 --> lintme.0var:1:4
  |
1 | fn f$0(v$0 int) -> int {
  |    ^^^
  = help: run 'zvar renumber --write FILE' to close the gaps

warning[unused]: parameter v$0 is never used
 --> lintme.0var:1:8
  |
1 | fn f$0(v$0 int) -> int {
  |        ^^^

warning[uncalled]: f$2 is never called
 --> lintme.0var:5:4
  |
5 | fn f$2() {
  |    ^^^
  = help: remove it, or call it from main or another function

warning[undocumented]: f$2 has no documentation
 --> lintme.0var:5:4
  |
5 | fn f$2() {
  |    ^^^
  = help: add a /// comment above it or call describe(f$2, "...")

warning[numbering]: variable numbers in main are not contiguous: missing v$1, v$2
 --> lintme.0var:9:1
  |
9 | main {
  | ^^^^
  = help: run 'zvar renumber --write FILE' to close the gaps

warning[unused]: v$0 is never read
 --> lintme.0var:10:9
   |
10 |     int v$0 = 1;
   |         ^^^

7 warnings
```

A clean file prints `no warnings`. A file that does not compile shows its errors and makes the exit status 1. Commands that take several files (`check`, `lint`, `fmt`) report a file that cannot be read and continue with the others; the exit status is then 1.

## info

```
zvar info [--docs-only] <FILE>
```

Lists every function, then `main`, with its signature, line, documentation and each parameter, variable and constant with its role, type and documentation. Roles are `parameter`, `variable`, `constant`, and `variable (block)` or `constant (block)` for entities declared inside an `if`, `else` or `while` body. With this `gcd.0var`:

```
/// Greatest common divisor of v$0 and v$1 (Euclid).
fn f$0(v$0 int, v$1 int) -> int {
    while (v$1 != 0) {
        int v$2 = v$0 % v$1;
        v$0 = v$1;
        v$1 = v$2;
    }
    ret v$0;
}

/// Prints the GCD of two fixed numbers.
main {
    /// First input
    int c$0 = 84;
    int c$1 = 36;
    describe(c$1, "Second input");
    describe(f$0, "Both arguments must be positive.");
    print(f$0(c$0, c$1));
}
```

```
$ zvar info gcd.0var
f$0(v$0 int, v$1 int) -> int  (line 2)
    Greatest common divisor of v$0 and v$1 (Euclid).
    Both arguments must be positive.
    v$0  parameter         int
    v$1  parameter         int
    v$2  variable (block)  int

main  (line 12)
    Prints the GCD of two fixed numbers.
    c$0  constant          int      First input
    c$1  constant          int      Second input

```

`--docs-only` leaves out entities without documentation:

```
$ zvar info --docs-only gcd.0var
f$0(v$0 int, v$1 int) -> int  (line 2)
    Greatest common divisor of v$0 and v$1 (Euclid).
    Both arguments must be positive.

main  (line 12)
    Prints the GCD of two fixed numbers.
    c$0  constant          int      First input
    c$1  constant          int      Second input

```

## doc

```
zvar doc [-o OUTPUT] <FILE>
```

Writes a Markdown reference of the same information to standard output, or to `OUTPUT` with `-o` (then it prints `wrote OUTPUT` to standard error). The title is the file name.

````
$ zvar doc gcd.0var
# gcd.0var

Entity reference generated by `zvar doc`.

## Functions

### `f$0(v$0 int, v$1 int) -> int`

Greatest common divisor of v$0 and v$1 (Euclid).
Both arguments must be positive.

| Entity | Role | Type | Line | Description |
|---|---|---|---|---|
| `v$0` | parameter | `int` | 2 |  |
| `v$1` | parameter | `int` | 2 |  |
| `v$2` | variable (block) | `int` | 4 |  |

## main

Prints the GCD of two fixed numbers.

| Entity | Role | Type | Line | Description |
|---|---|---|---|---|
| `c$0` | constant | `int` | 14 | First input |
| `c$1` | constant | `int` | 15 | Second input |
````

## fmt

```
zvar fmt [--check | --write] <FILES>...
```

Formats source files. Without options, prints the formatted text of each file to standard output.

| Option | Effect |
|---|---|
| `--check` | Write nothing. Print `would reformat FILE` for each file that is not formatted, and exit with status 1 if there is any. |
| `-w`, `--write` | Rewrite files in place. Prints `formatted FILE` for each file that changed. |

`--check` and `--write` cannot be combined.

Formatting rules:

- Four spaces of indentation per block level.
- One statement per line; an expression that spanned several lines is joined onto one line.
- Opening braces on the same line; `} else {` and `} else if (...) {` on one line.
- Spaces around binary operators and assignment operators, and after commas. No space between a function or built-in and its `(`, or inside parentheses and brackets.
- Empty blocks are written `{}`.
- At most one blank line in a row inside a block, and exactly one blank line between top-level items.
- Comments and `///` documentation are kept. A comment at the end of a line is kept there, after one space.

The formatter works on the token stream, so it keeps comments, but it refuses to format a file with syntax errors (it reports them and exits with status 1). A file with type errors is formatted.

With this `messy.0var`:

```
// A messy file
fn f$0(v$0 int,v$1 int)->int{ret v$0+v$1;}


main{int v$0=f$0(1,2);
if(v$0>2){print("big");}
else{print("small");}
int[] v$1=[1,2,3];v$1[0]+=-1;
   print(v$1);  // trailing comment
}
```

```
$ zvar fmt messy.0var
// A messy file
fn f$0(v$0 int, v$1 int) -> int {
    ret v$0 + v$1;
}

main {
    int v$0 = f$0(1, 2);
    if (v$0 > 2) {
        print("big");
    } else {
        print("small");
    }
    int[] v$1 = [1, 2, 3];
    v$1[0] += -1;
    print(v$1); // trailing comment
}
$ zvar fmt --check messy.0var
would reformat messy.0var
$ zvar fmt --write messy.0var
formatted messy.0var
```

## renumber

```
zvar renumber [--write] <FILE>
```

Rewrites entity numbers so they are contiguous: functions become `f$0, f$1, ...` in source order; inside each function and `main`, parameters and declarations become `v$0, v$1, ...` and `c$0, c$1, ...` in declaration order. Only entity tokens change, so formatting is kept. Text in comments, `///` documentation and strings is not changed, so check comments that mention entity numbers afterwards. The file must compile.

Without `--write` the result goes to standard output; with `-w` or `--write` the file is rewritten and `renumbered FILE` is printed to standard error. For the `lintme.0var` file above:

```
$ zvar renumber lintme.0var
fn f$0(v$0 int) -> int {
    ret 1;
}

fn f$1() {
    print("never called");
}

main {
    int v$0 = 1;
    int v$1 = 2;
    print(f$0(v$1));
}
```

## repl

```
zvar repl [--show-bytecode]
```

Starts an interactive session. `--show-bytecode` prints the bytecode of every input before it runs.

Each input is compiled as the body of `main`, with the variables, constants and functions from earlier inputs already defined. What you can enter:

- Statements ending in `;` or `}`, for example `int v$0 = 5;` or a `while` loop. Variables and constants declared at the top level of an input stay defined for the rest of the session.
- An expression without a trailing `;`. Its value is printed. An expression without a value, such as a call to a function with no return type, is run as a statement.
- One or more function definitions starting with `fn`. The REPL answers `defined f$N`. Defining a function with an existing number replaces it. Function definitions cannot be mixed with statements in one input.

If an input has an unclosed `{`, `(` or `[`, or its last line is a `///` comment, the REPL shows the `....>` prompt and reads more lines before it evaluates the input. A `///` line typed on its own therefore documents the function or declaration on the next line.

If an input fails to compile or stops with a runtime error, the session is left as it was before that input. Output printed before a runtime error remains on the screen. Positions in REPL error messages are relative to the input: line 1 is the first line you typed.

| Command | Effect |
|---|---|
| `:help`, `:h` | Show the list of commands. |
| `:vars` | List variables and constants with their types, current values and documentation. |
| `:funcs` | Print the source of every defined function. |
| `:reset` | Forget all variables, constants and functions. |
| `:quit`, `:q`, `exit`, `quit`, Ctrl-D | Leave. |

A session:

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
0var> :funcs
fn f$0(v$0 int) -> int { ret v$0 * v$0; }
0var> v$0 = "x";
error: type mismatch: expected int, found str
 --> <repl>:1:7
  |
1 | v$0 = "x";
  |       ^^^
  = help: convert with int(...)
0var> :quit
```

Multi-line input:

```
0var> int[] v$0 = [];
0var> int v$1 = 0;
0var> while (v$1 < 3) {
....>     v$0 = push(v$0, v$1 * v$1);
....>     v$1 += 1;
....> }
0var> v$0
[0, 1, 4]
0var> :reset
session cleared
0var> :vars
no variables
```

`read()` in the REPL reads the next line typed after the input.

## Exit codes

| Status | Meaning |
|---|---|
| 0 | Success. `lint` without `-D` also returns 0 when it only found warnings. |
| 1 | A compile error, runtime error, unreadable or unwritable file, unsupported extension, invalid bytecode, `fmt --check` found files to reformat, or `lint -D` found warnings. |
| 2 | Invalid command-line usage, such as an unknown option or a missing argument. |

For `check`, `lint` and `fmt` with several files, the status is 1 if any file failed.

## Colors

Diagnostics are colored only when standard error is a terminal. Two settings turn colors off:

- the `--no-color` option, which every command accepts (`zvar --no-color check FILE` or `zvar check --no-color FILE`);
- the `NO_COLOR` environment variable, set to any value.
