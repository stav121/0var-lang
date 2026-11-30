# Language guide

This guide teaches 0var one feature at a time. Every program on this page was run with `zvar run`, and the output shown below each one is what it printed. The precise rules are in the [language reference](language-reference.md).

## 1. Entities instead of names

0var has no identifiers. Everything you would normally name is an entity: a kind prefix, a `$` and a number.

| Entity | Kind | Example |
|---|---|---|
| `v$N` | variable or function parameter | `int v$0 = 1;` |
| `c$N` | constant | `int c$0 = 10;` |
| `f$N` | function | `fn f$0(v$0 int) -> int { ... }` |

The meaning that a name would carry goes into documentation instead: `///` comments before a declaration, or `describe(...)` statements. The tools show that documentation next to each entity (`zvar info`, `zvar doc`), and `zvar lint` warns about functions that have none.

```
/// Area of a rectangle.
fn f$0(v$0 int, v$1 int) -> int {
    ret v$0 * v$1;
}

main {
    /// Width in metres
    int c$0 = 4;
    /// Height in metres
    int c$1 = 3;
    int v$0 = f$0(c$0, c$1);
    print(v$0);
}
```

Output:

```
12
```

Any other word is an error. Writing `int x = 5;` gives:

```
error: unknown word 'x'
 --> e1.0var:2:9
  |
2 |     int x = 5;
  |         ^
  = help: 0var has no names: use v$N for variables, c$N for constants and f$N for functions
```

Numbers do not have to start at 0 or be contiguous, and they cannot have leading zeros (`v$01` is an error). This program is valid:

```
fn f$7(v$3 int) -> int {
    ret v$3 + 1;
}

main {
    int v$10 = f$7(1);
    print(v$10);
}
```

Output:

```
2
```

`zvar lint` reports the gaps and `zvar renumber` rewrites the file with contiguous numbers. See [Scopes and numbering](#11-scopes-and-numbering) for how numbers are shared between functions.

## 2. Types and declarations

There are three basic types and arrays of them:

| Type | Values | Value when declared without `=` |
|---|---|---|
| `int` | 64-bit signed integers | `0` |
| `str` | immutable UTF-8 strings | `""` |
| `bool` | `true`, `false` | `false` |
| `T[]` | arrays of `T`, for example `int[]`, `str[][]` | `[]` |

A declaration is a type, an entity and an optional initial value. Constants (`c$N`) must have one and cannot be assigned later.

```
main {
    int v$0;
    str v$1;
    bool v$2;
    int[] v$3;
    print(v$0);
    print(v$1);
    print(v$2);
    print(v$3);
    int c$0 = 10 * 3;
    print(c$0);
}
```

Output (the second line is the empty string):

```
0

false
[]
30
```

There are no implicit conversions. `int v$0 = "five";` is a compile error, and so is `"total: " + 3`. Use `str(...)` and `int(...)` to convert (see [Strings](#4-strings)).

Assignment uses `=`, and the compound forms `+= -= *= /= %=` are shorthand for `x = x op e`:

```
v$0 = 10;
v$0 += 5;
```

## 3. Operators and precedence

From highest to lowest precedence:

| Level | Operators |
|---|---|
| 1 | indexing `a[i]` |
| 2 | unary `-`, `!` |
| 3 | `*` `/` `%` |
| 4 | `+` `-` |
| 5 | `<` `>` `<=` `>=` |
| 6 | `==` `!=` |
| 7 | `&&` |
| 8 | `\|\|` |

Binary operators are left-associative. Parentheses override the order.

```
main {
    print(2 + 3 * 4);
    print(10 - 4 - 3);
    print(-2 * 3);
    print(1 + 2 == 3 && !false);
    print(7 / 2);
    print(-7 / 2);
    print(-7 % 3);
}
```

Output:

```
14
3
-6
true
3
-3
-1
```

Integer division truncates toward zero, and the sign of `%` follows the left operand. Division or remainder by zero and integer overflow stop the program with a runtime error.

`&&` and `||` take `bool` operands and short-circuit: in `false && 1 / 0 == 1` the division never runs. `==` and `!=` compare two values of the same type, including whole arrays. `<`, `>`, `<=` and `>=` compare two `int`s or two `str`s. A chain such as `1 < 2 < 3` parses, but fails type checking because `1 < 2` is a `bool`.

## 4. Strings

String literals use double quotes and stay on one line. The escapes are `\n`, `\t`, `\r`, `\0`, `\\` and `\"`. Strings hold any UTF-8 text; `len` counts characters and indexing returns a one-character string.

```
main {
    str v$0 = "naïve";
    print(len(v$0));
    print(v$0[2]);
    print("tab:\there");
    print("quote: \"0var\"");
    print("abc" + "def");
    print("apple" < "banana");
    print("count: " + str(3));
}
```

Output:

```
5
ï
tab:	here
quote: "0var"
abcdef
true
count: 3
```

`+` joins two strings, never a string and a number: convert the number with `str(...)` first. `str(x)` works on any value and returns the text that `print` would write. `int(x)` parses a string (spaces around the number are allowed) and fails at runtime if the text is not a number.

Strings cannot be changed in place. `v$0[0] = "x";` is a compile error ("strings cannot be changed in place"); build a new string with `+` and assign it.

## 5. Control flow

`if` takes a condition in parentheses and a block in braces. `else if` chains are allowed. The condition must be a `bool`: there is no truthiness, so write `v$0 != 0` rather than `v$0`.

```
fn f$0(v$0 int) -> str {
    if (v$0 % 15 == 0) {
        ret "FizzBuzz";
    } else if (v$0 % 3 == 0) {
        ret "Fizz";
    } else if (v$0 % 5 == 0) {
        ret "Buzz";
    }
    ret str(v$0);
}

main {
    int v$0 = 9;
    while (v$0 <= 15) {
        print(f$0(v$0));
        v$0 += 1;
    }
}
```

Output:

```
Fizz
Buzz
11
Fizz
13
14
FizzBuzz
```

`while` repeats its block while the condition is `true`. `break` leaves the innermost loop and `continue` starts its next iteration; both are errors outside a loop.

```
main {
    int v$0 = 0;
    while (true) {
        v$0 += 1;
        if (v$0 % 2 == 0) {
            continue;
        }
        if (v$0 > 7) {
            break;
        }
        print(v$0);
    }
}
```

Output:

```
1
3
5
7
```

Whitespace, including newlines, has no meaning, so an expression or an `else` may continue on the next line. `ret;` inside `main` ends the program.

## 6. Functions and recursion

Functions are declared at the top level with `fn`, a function entity, a parameter list and an optional return type. Each parameter is written entity first, then type: `v$0 int`. A function with `-> T` must return a `T` on every path with `ret value;`. A function without a return type returns nothing; use `ret;` to leave it early.

Functions may appear before or after `main` and may call each other in any order, including recursively.

```
/// Factorial of v$0, computed recursively.
fn f$0(v$0 int) -> int {
    if (v$0 <= 1) {
        ret 1;
    }
    ret v$0 * f$0(v$0 - 1);
}

/// Prints v$0 between brackets. Returns nothing.
fn f$1(v$0 str) {
    print("[" + v$0 + "]");
}

main {
    f$1(str(f$0(10)));
}
```

Output:

```
[3628800]
```

Each call gets its own copies of the parameters and local variables, so recursion works as expected. Parameters are variables: a function may assign to them without affecting the caller. The call depth is limited to 10,000 frames; deeper recursion stops with "call depth limit (10000) exceeded while calling f$N; is the recursion unbounded?".

The compiler checks calls: the function must exist, the number and types of the arguments must match, and a function without a return type cannot be used as a value.

## 7. Arrays

An array literal lists its elements in brackets: `[1, 2, 3]`. All elements must have the same type. Arrays nest (`int[][]`). `a[i]` reads an element, `a[i] = x` and `a[i] op= x` change one, `len(a)` gives the length, and `+` joins two arrays.

```
main {
    int[] v$0 = [5, 3, 8];
    print(v$0[0]);
    print(len(v$0));
    v$0[1] = 4;
    v$0 = push(v$0, 1);
    print(v$0);
    int[] v$1 = v$0;
    v$1[0] = 0;
    print(v$0);
    print(v$1);
    int[][] v$2 = [[1, 2], [3, 4]];
    v$2[1][0] *= 10;
    print(v$2);
    int[] v$3;
    v$3 += [7, 8];
    print(v$3);
}
```

Output:

```
5
3
[5, 4, 8, 1]
[5, 4, 8, 1]
[0, 4, 8, 1]
[[1, 2], [30, 4]]
[7, 8]
```

Two rules differ from many languages.

Arrays have value semantics. Assigning an array or passing it to a function copies it. In the program above, changing `v$1[0]` left `v$0` unchanged. A function that should change an array must return the new array, and the caller assigns it:

```
/// Sum of the elements of v$0.
fn f$0(v$0 int[]) -> int {
    int v$1 = 0;
    int v$2 = 0;
    while (v$2 < len(v$0)) {
        v$1 += v$0[v$2];
        v$2 += 1;
    }
    ret v$1;
}

/// Returns v$0 with every element doubled.
fn f$1(v$0 int[]) -> int[] {
    int v$1 = 0;
    while (v$1 < len(v$0)) {
        v$0[v$1] *= 2;
        v$1 += 1;
    }
    ret v$0;
}

main {
    int[] v$0 = [1, 2, 3];
    int[] v$1 = f$1(v$0);
    print(v$0);
    print(v$1);
    print(f$0(v$1));
}
```

Output:

```
[1, 2, 3]
[2, 4, 6]
12
```

`push` returns a copy. `push(a, x)` returns a new array with `x` appended and leaves `a` as it was. To grow an array, assign the result: `v$0 = push(v$0, 1);`. Calling `push(v$0, 1);` on its own has no effect.

Indexing outside the array is a runtime error, for example "index 3 is out of bounds for length 1". The empty literal `[]` fits any array type.

## 8. Input with read() and int()

`read()` returns the next line of standard input as a `str`, without the line ending (both `\n` and `\r\n` are removed). At the end of input it returns `""`. Combine it with `int(...)` to read numbers.

```
/// Adds numbers from standard input until an empty line or end of input.
main {
    int v$0 = 0;
    str v$1 = read();
    while (v$1 != "") {
        v$0 += int(v$1);
        v$1 = read();
    }
    print("total: " + str(v$0));
}
```

```
$ printf '4\n 5\n-2\n' | zvar run sum.0var
total: 7
```

A line that is not a number stops the program:

```
$ printf '4\nx\n' | zvar run sum.0var
error: runtime error in main: cannot convert "x" to int
 --> sum.0var:6:16
  |
6 |         v$0 += int(v$1);
  |                ^^^^^^^^
```

`int` also accepts an `int` (unchanged) or a `bool` (`true` is 1, `false` is 0).

## 9. Documentation with /// and describe

Because entities have no names, documentation is part of the language. A `///` comment directly before a function, `main` or a declaration attaches to it; several `///` lines are joined. A `///` comment before any other statement is ignored. `describe(entity, "text")` adds more text to an entity that is already declared (functions can be described from anywhere). It is handled entirely by the compiler and produces no code.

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

This prints `12`. `zvar info` lists each entity with its role, type and documentation:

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

`zvar doc` writes the same information as Markdown. Parameters cannot carry a `///` comment; describe them with `describe(v$0, "...")` inside the function, or in the function's own comment as above.

`zvar renumber` changes entity numbers in code only. If a comment mentions `v$0` and renumbering changes that entity, update the comment by hand.

## 10. A complete program

The pieces above combine into ordinary programs. More complete examples, each with its expected output, are in [examples/](../examples/README.md): for instance `fizzbuzz.0var`, `primes.0var`, `bubble_sort.0var` and `matrix.0var`, and `greeting.0var` and `sum_numbers.0var` for input.

## 11. Scopes and numbering

- Each function, and `main`, numbers its entities independently. `v$0` in `f$0` and `v$0` in `main` are unrelated.
- Functions are global: any function can call any other.
- Every block (`if`, `else`, `while` body) opens a scope. An entity declared inside it is visible only until the closing brace.
- An entity cannot be declared again while an earlier declaration with the same number is visible. This includes parameters, so a function with parameter `v$0` cannot declare `int v$0` in its body. Sibling blocks may reuse a number, and so may code after the block ends.

```
fn f$0(v$0 int) -> int {
    int v$1 = v$0 * 2;
    ret v$1;
}

main {
    int v$0 = 10;
    int v$1 = f$0(v$0);
    while (v$1 > 15) {
        int v$2 = v$1 - 1;
        v$1 = v$2;
    }
    print(v$1);
}
```

Output:

```
15
```

Redeclaring a visible entity is an error, and the help line suggests the lowest free number:

```
error: v$0 is already declared at 2:9
 --> e4.0var:4:13
  |
4 |         int v$0 = 2;
  |             ^^^
  = help: each number can be declared once per scope chain; v$1 is free
```

## 12. Common errors

The compiler reports errors phase by phase: all lexical errors, or else all syntax errors, or else all type and scope errors. Each comes with the file, line, column, a source excerpt and often a help line. These are the ones you will meet most often.

| Message | Meaning |
|---|---|
| `unknown word 'x'` | You wrote a name. Use `v$N`, `c$N` or `f$N`. |
| `expected ';' after this, found print` | A statement is missing its `;`. The caret points at the end of the previous statement. |
| `type mismatch: expected int, found str` | A value of the wrong type was assigned, passed or returned. The help line suggests `int(...)` or `str(...)`. |
| `operator '+' cannot be applied to int and str` | The operator does not accept this pair of types. Convert one side first. |
| `if condition must be bool, found int` | Conditions are not converted. Compare explicitly, for example `v$0 != 0`. |
| `v$9 is not declared in this scope` | The entity was never declared, or was declared in a block that has ended. |
| `v$0 is already declared at 2:9` | The number is taken in this scope chain. Use another one. |
| `cannot assign to constant c$0` | Constants never change. Declare a variable instead. |
| `f$0 takes 1 argument, but 2 were given` | Wrong number of arguments. |
| `f$0 can reach the end without returning an int` | Some path through the function has no `ret`. |
| `f$0 does not return a value` | A function without a return type was used as a value. |
| `'break' can only be used inside a while loop` | `break` or `continue` outside a loop. |
| `strings cannot be changed in place` | Build a new string with `+` instead of assigning to `s[i]`. |
| `program has no main block` | Every program needs exactly one `main { ... }`. |

Runtime errors name the function and point at the expression that failed:

```
error: runtime error in f$0: division by zero
 --> r1.0var:2:9
  |
2 |     ret 100 / v$0;
  |         ^^^^^^^^^
```

The full list of runtime errors is in the [reference](language-reference.md#runtime-errors).
