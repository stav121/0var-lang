# Language reference

This page defines what the `zvar` compiler accepts and how programs behave. For a gentler introduction, read the [language guide](language-guide.md).

## Lexical structure

**Source text.** UTF-8; a leading byte order mark is ignored. Line endings may be `\n`, `\r\n` or `\r`. Whitespace, including newlines, separates tokens and has no other meaning: a statement may span several lines.

**Comments.**

| Form | Meaning |
|---|---|
| `// text` | Line comment, ignored. |
| `/// text` | Documentation comment (exactly three slashes). Leading spaces after `///` are removed. Attaches to the next function, `main` or declaration. |
| `//// text` | Four or more slashes: a plain line comment. |

There are no block comments.

**Entities.** A kind letter, `$`, and a decimal number from 0 to 4294967295 with no leading zeros: `v$N` (variable or parameter), `c$N` (constant), `f$N` (function). `v$01`, `v$` and `v$4294967296` are errors. Any other word that is not a keyword is an error ("unknown word").

**Integer literals.** Decimal digits only. The value must fit a 64-bit signed integer (at most 9223372036854775807). A literal followed directly by letters (`12ab`) is an error. There are no negative literals: `-5` is unary minus applied to `5`, which the compiler folds into the constant -5. Because the literal 9223372036854775808 does not fit, the smallest `int` cannot be written as a literal; compute it, for example `-9223372036854775807 - 1`.

**String literals.** Double quotes, on one line. Escapes:

| Escape | Character |
|---|---|
| `\n` | line feed |
| `\t` | tab |
| `\r` | carriage return |
| `\0` | NUL |
| `\\` | backslash |
| `\"` | double quote |

Any other escape is an error, and so is a string that reaches the end of the line.

**Keywords.** `fn main ret if else while break continue true false int str bool describe print read len push`

**Operators.** `+ - * / % = += -= *= /= %= == != < > <= >= && || ! ->`

**Delimiters.** `( ) { } [ ] ; ,`

## Grammar

EBNF. `VAR`, `CONST` and `FUNC` are `v$N`, `c$N` and `f$N` tokens; `INT` and `STRING` are literals; `doc` is a `///` comment.

```
program    = { doc } { item } ;
item       = { doc } ( function | main ) ;
function   = "fn" FUNC "(" [ param { "," param } ] ")" [ "->" type ] block ;
param      = VAR type ;
main       = "main" block ;
type       = ( "int" | "str" | "bool" ) { "[" "]" } ;
block      = "{" { { doc } statement } "}" ;
statement  = type ( VAR | CONST ) [ "=" expr ] ";"
           | lvalue assign_op expr ";"
           | "if" "(" expr ")" block [ "else" ( block | if_stmt ) ]
           | "while" "(" expr ")" block
           | "break" ";" | "continue" ";"
           | "ret" [ expr ] ";"
           | "describe" "(" ( VAR | CONST | FUNC ) "," STRING ")" ";"
           | expr ";" ;
if_stmt    = "if" "(" expr ")" block [ "else" ( block | if_stmt ) ] ;
lvalue     = ( VAR | CONST ) { "[" expr "]" } ;      (* parentheses around it are allowed *)
assign_op  = "=" | "+=" | "-=" | "*=" | "/=" | "%=" ;
expr       = or ;
or         = and { "||" and } ;
and        = equality { "&&" equality } ;
equality   = comparison { ( "==" | "!=" ) comparison } ;
comparison = additive { ( "<" | ">" | "<=" | ">=" ) additive } ;
additive   = mult { ( "+" | "-" ) mult } ;
mult       = unary { ( "*" | "/" | "%" ) unary } ;
unary      = ( "-" | "!" ) unary | postfix ;
postfix    = primary { "[" expr "]" } ;
primary    = INT | STRING | "true" | "false" | VAR | CONST
           | FUNC "(" args ")"
           | ( "print" | "read" | "len" | "push" | "int" | "str" ) "(" args ")"
           | "[" [ expr { "," expr } [ "," ] ] "]"
           | "(" expr ")" ;
args       = [ expr { "," expr } ] ;
```

Notes:

- A `CONST` declaration requires `= expr`. Assigning to a `CONST` parses, then fails semantic analysis.
- An array literal may end with a trailing comma.
- Parameters cannot have a `///` comment; use `describe` inside the function.

## Precedence

| Level (highest first) | Operators | Associativity |
|---|---|---|
| 1 | `a[i]` (postfix indexing) | left |
| 2 | unary `-`, `!` | right (prefix) |
| 3 | `*` `/` `%` | left |
| 4 | `+` `-` | left |
| 5 | `<` `>` `<=` `>=` | left |
| 6 | `==` `!=` | left |
| 7 | `&&` | left |
| 8 | `\|\|` | left |

Comparisons chain in the grammar (`a < b < c`), but the result then fails type checking because the left side is a `bool`.

## Types

| Type | Values | Default (declaration without `=`) |
|---|---|---|
| `int` | 64-bit signed integer | `0` |
| `str` | immutable UTF-8 string | `""` |
| `bool` | `true`, `false` | `false` |
| `T[]` | array of `T`; `T` may itself be an array | `[]` |

- Arrays have value semantics: assignment, argument passing and returning copy the array. After `int[] v$1 = v$0; v$1[0] = 9;`, `v$0` is unchanged.
- The literal `[]` has an unknown element type and is accepted wherever any array type is expected.
- A function without `-> type` returns no value. Using its call as a value is a compile error.
- There are no implicit conversions. Use `int(...)` and `str(...)`.

## Type rules for operators

| Operator | Operand types | Result | Notes |
|---|---|---|---|
| `+` | `int, int` | `int` | Overflow is a runtime error. |
| `+` | `str, str` | `str` | Concatenation. |
| `+` | `T[], T[]` | `T[]` | Concatenation. |
| `-` `*` | `int, int` | `int` | Overflow is a runtime error. |
| `/` | `int, int` | `int` | Truncates toward zero. Division by zero and overflow are runtime errors. |
| `%` | `int, int` | `int` | Sign follows the left operand. Remainder by zero is a runtime error. |
| `==` `!=` | same type, any type | `bool` | Arrays compare element by element. |
| `<` `>` `<=` `>=` | `int, int` or `str, str` | `bool` | Strings compare by their UTF-8 bytes. |
| `&&` `\|\|` | `bool, bool` | `bool` | Short-circuit: the right side runs only when needed. |
| `!` | `bool` | `bool` | |
| unary `-` | `int` | `int` | Negating the smallest `int` is an overflow error. |
| `a[i]` | `T[], int` | `T` | Out-of-range index is a runtime error. |
| `a[i]` | `str, int` | `str` | One character (not byte); out of range is a runtime error. |

Comparing values of different types with `==` is an error ("cannot compare int with bool").

## Statements

| Statement | Rules |
|---|---|
| `T v$N;` `T v$N = e;` | Declares a variable. Without `=`, it holds the type's default. `e` must have type `T`. |
| `T c$N = e;` | Declares a constant. The initializer may be any expression of type `T`. |
| `x = e;` | `x` must be a variable. `e` must have the variable's type. |
| `x op= e;` | `op` is one of `+ - * / %`. Valid when `x op e` type-checks and its result has the type of `x`. |
| `x[i]...[j] = e;` `x[i] op= e;` | `x` must be an array variable; strings cannot be changed in place. Each index is evaluated once, also for compound assignment. |
| `if (c) { } else if (c) { } else { }` | `c` must be `bool`. Each branch is a new scope. |
| `while (c) { }` | `c` must be `bool`. The body is a new scope. |
| `break;` `continue;` | Only inside `while`; they apply to the innermost loop. |
| `ret e;` | In a function with return type `T`; `e` must be a `T`. |
| `ret;` | In a function without a return type, or in `main`, where it ends the program. |
| `describe(entity, "text");` | Appends text to the entity's documentation at compile time. The entity must be declared and visible at that point; functions are always visible. Generates no code. |
| `e;` | Evaluates any expression; a value it produces is discarded. |

A function with a return type must return on every path. The compiler treats an `if` whose branches all return, and a `while (true)` loop that contains no `break`, as returning.

## Built-in functions

| Call | Arguments | Result | Behaviour |
|---|---|---|---|
| `print(x)` | any value | none | Writes `x` and a newline. Arrays print as `[1, 2]`; strings inside arrays are quoted: `["a", "b"]`. |
| `read()` | none | `str` | One line of standard input without its `\n` or `\r\n`. Returns `""` at end of input. |
| `len(x)` | `str` or `T[]` | `int` | Number of characters in a string or elements in an array. |
| `push(a, x)` | `T[]`, `T` | `T[]` | A copy of `a` with `x` appended. `a` itself is not changed. |
| `int(x)` | `str`, `int` or `bool` | `int` | Parses a string; spaces around the number and a leading `+` or `-` are allowed. Runtime error if the text is not a number. `true` is 1, `false` is 0. |
| `str(x)` | any value | `str` | The text that `print` would write, without the newline. |
## Program structure

- A program is a sequence of functions and exactly one `main` block, in any order. A missing `main` and a second `main` are both errors.
- Two functions with the same `f$N` are an error.
- Declarations and other statements are only allowed inside `main` or a function body.
- Functions may call each other in any order, including recursion and mutual recursion.
- Each function and `main` has its own entity numbering. Within one function, an entity cannot be declared again while an earlier declaration with the same name is visible (this includes parameters). Sibling blocks and code after a block may reuse a number.

## Documentation

- One or more `///` lines directly before a function, `main` or a declaration attach to it. A `///` comment before any other statement is ignored.
- `describe(entity, "text")` appends a line to the entity's documentation.
- `zvar info` and `zvar doc` show the combined text. `zvar lint` warns about functions without documentation, and with `--strict` about every parameter, variable and constant without it.

## Diagnostics

Compile errors include the file, line and column, a source excerpt with carets under the problem, and often a `help` line. Errors are reported phase by phase. If there are lexical errors, all of them are reported and parsing does not start. Otherwise all syntax errors are reported (the parser skips to the end of the faulty statement and continues) and type checking does not start. Otherwise all semantic errors are reported. Fixing one phase can therefore reveal errors from the next.

## Runtime errors

A runtime error stops the program with exit status 1. When the source is available, the message names the function and shows the failing expression:

```
error: runtime error in f$0: division by zero
 --> r1.0var:2:9
  |
2 |     ret 100 / v$0;
  |         ^^^^^^^^^
```

When running a `.zbc` file, which carries line and column numbers but no source text, the position is given inline:

```
error: runtime error in f$0 at 2:9: division by zero
```

| Message | Cause |
|---|---|
| `division by zero` | `/` with a zero right operand. |
| `remainder by zero` | `%` with a zero right operand. |
| `integer overflow` | `+`, `-`, `*`, `/` or unary `-` outside the 64-bit range. |
| `index N is out of bounds for length L` | Reading or writing an array element, or reading a string character, outside the valid range. |
| `cannot convert "TEXT" to int` | `int(...)` on a string that is not a number. |
| `call depth limit (10000) exceeded while calling f$N; is the recursion unbounded?` | More than 10,000 nested calls. |
| `operand stack overflow` | More than 1,048,576 values on the operand stack. |

Other messages, such as `invalid local slot` or `operand stack underflow`, only occur with damaged bytecode files.

## Limits

| Limit | Value |
|---|---|
| `int` range | -9223372036854775808 to 9223372036854775807 |
| Entity numbers | 0 to 4294967295 |
| Call depth | 10,000 frames |
| Operand stack | 1,048,576 values |
| Nesting of blocks, parentheses and unary operators, counted together | 64 levels (compile error `code is nested too deeply`) |
| Height of one expression tree, for example terms in a sum | 512 levels (compile error `expression is too long`) |

The two compile-time limits keep the compiler's recursive passes within the native stack; programs written by hand stay far below them.
