# Examples

Each program in this folder has a matching `.out` file with the output it prints. Programs that read standard input also have a `.in` file with sample input.

## Running an example

From the repository root:

```sh
cargo run -- run examples/hello.0var
```

With the built binary, pass the `.in` file as standard input when the program reads input:

```sh
target/debug/zvar run examples/greeting.0var < examples/greeting.in
```

To compare a run with the expected output:

```sh
target/debug/zvar run examples/fizzbuzz.0var | diff examples/fizzbuzz.out -
```

`zvar info FILE` and `zvar doc FILE` list the documentation attached to each entity. `documentation.0var` is written to be read with these two commands.

## Programs

| File | What it shows | Needs input |
|---|---|---|
| `hello.0var` | Printing, string concatenation, `str()` | no |
| `strings.0var` | `len`, indexing by character on a non-ASCII string, reversing a string, comparisons | no |
| `loops.0var` | `while`, `break`, `continue`, `+=`, `-=`, `*=`, `%=` | no |
| `arrays.0var` | Array literals, indexing, index assignment, `push`, `len`, `+`, `int[][]`, copies | no |
| `fizzbuzz.0var` | FizzBuzz from 1 to 15 with `if` / `else if` | no |
| `primes.0var` | Sieve of Eratosthenes up to 50 with a `bool[]` | no |
| `bubble_sort.0var` | A function that takes and returns `int[]` | no |
| `factorial.0var` | Recursive and iterative factorial, compared for 0 to 10 | no |
| `gcd.0var` | Euclid's algorithm and the least common multiple | no |
| `collatz.0var` | Collatz step counts and the longest chain below 30 | no |
| `matrix.0var` | 3x3 matrix multiplication with nested loops | no |
| `palindrome.0var` | A function returning `bool`, checked on several words | no |
| `documentation.0var` | `///` comments, `describe` on parameters, constants and functions | no |
| `greeting.0var` | `read()` and `int()` | yes, `greeting.in` |
| `sum_numbers.0var` | Reading numbers until an empty line, then count, sum, min, max | yes, `sum_numbers.in` |
| `fibonacci.0var` | Recursive Fibonacci | no |
| `simple_return.0var` | A function that returns its argument | no |
| `arithmetic.zvar` | The four arithmetic operators | no |
| `control_flow.zvar` | `if` / `else` with `&&`, `\|\|` and `!` | no |
| `function_demo.zvar` | Two functions with `describe` | no |
| `precedence.zvar` | `*` binds tighter than `+` | no |
| `tax_calculation.zvar` | A constant used in a price calculation | no |
| `0var/` | Small programs: arithmetic, precedence, constants, a function call | no |
| `zvar/` | The same small programs with the `.zvar` extension | no |

Both `.0var` and `.zvar` extensions are accepted by the compiler.
