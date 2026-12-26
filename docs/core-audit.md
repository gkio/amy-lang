# Audit of the core language

What Amy's core language and built-ins do, compared with [SPEC.md](../SPEC.md), and the test that shows it. Asked for in [#41](https://github.com/gkio/amy-lang/issues/41).

- **Started from** `c22d062`, 2026-12-24. The first run, before any change, passed the whole suite.
- **Computer:** Apple M1 Max, macOS 27.0, Apple clang 21.0.0, Rust 1.100.0, `amy` built with `--release`. The suite also ran on Linux x86-64.
- **Commands,** all from the root of the repository:

```sh
cargo test --release --workspace                                   # everything
AMY_CASES=audit cargo test --release -p amy_cli --test cases       # the cases that the audit added
cargo test --release -p amy_cli --test audit                       # rejected programs, imports, random searches
AMY_CASES=sort cargo test --release -p amy_cli --test cases        # one row: part of the name of its case
cargo clippy --workspace --all-targets --locked -- -D warnings
```

## How to read the tables

- **In Amy** says whether the feature is there: `yes`, `missing`, or `left out on purpose`. It says nothing about the tests.
- **`-O3`, Sanitized, `amy test`** say how the row was run: an ordinary build, one with `--sanitize`, and Amy's own code generator. A case that passes gave the same output in each. `-` means the row is not run that way: a program that has to be rejected is only compiled, and tests in Rust choose their own way.
- **Result** is `pass`; `fixed` if the audit found it wrong and it passes since; or `message unclear` if a program is rejected, as it should be, but the message does not say what to write instead.
- `audit.rs` has a table, `REJECTED`, whose entries start with the number of the row, and name the message and its place.

## Totals

| | Rows |
| --- | --- |
| pass | 284 |
| fixed | 15 |
| message unclear ([#51](https://github.com/gkio/amy-lang/issues/51)) | 18 |
| wrong and not fixed | 0 |
| untested or blocked | 0 |
| **all** | **317** |

288 of the features are there, 16 are missing and 13 are left out on purpose.

Parts that depend on the computer:

- `"audio"` (R24) and `"ui"` (R25) need a sound device and a graphics processor. Without them, as on the CI and on servers, these tests end early and prove nothing. They ran on the Mac.
- `--sanitize=thread` needs a library that some Linux systems do not have.
- Linux on arm64 was not tested. Windows is not supported.

## Rows

### Values and expressions

| | Feature | Expected | Source | In Amy | Tests | `-O3` | Sanitized | `amy test` | Result | Observed, issue |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| V1 | integer literal without a type | is an `i64` | SPEC Types | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy), [literal_variable](../crates/amy_cli/tests/cases/literal_variable.amy) | pass | pass | pass | pass | as expected |
| V2 | hex, octal, binary, `_` in numbers | same value as decimal | not documented (lexer) | yes | [audit_values](../crates/amy_cli/tests/cases/audit_values.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | pass | pass | pass | as expected |
| V3 | float literal, exponent | `f64` | SPEC Types | yes | [floats](../crates/amy_cli/tests/cases/floats.amy) | pass | pass | pass | pass | as expected |
| V4 | literal too large for 64 bits | rejected at the literal | not documented (lexer) | yes | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | as expected |
| V5 | literal too large for its type | rejected: does not fit | SPEC Types | yes | [fail_literal](../crates/amy_cli/tests/cases/fail_literal.amy), [fail_literal_variable](../crates/amy_cli/tests/cases/fail_literal_variable.amy) | pass | - | - | pass | as expected |
| V6 | smallest and largest of all eight integer types | print and compare exactly | SPEC Types | yes | [strings](../crates/amy_cli/tests/cases/strings.amy), [integers.rs](../crates/amy_cli/tests/integers.rs) | pass | pass | pass | pass | as expected |
| V7 | wrap-around of `+ - *` on every width | keeps the low bits | SPEC Operators | yes | [integers.rs](../crates/amy_cli/tests/integers.rs), [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| V8 | `/` and `%` on negative integers | round towards zero; sign of the left side | SPEC Operators | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| V9 | smallest `/ -1` | wraps to the smallest, no trap | SPEC Operators | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| V10 | integer `/ 0` and `% 0` | panic, exit 101 | SPEC Panics | yes | [panic_division](../crates/amy_cli/tests/cases/panic_division.amy) | pass | pass | pass | pass | as expected |
| V11 | float `/ 0`, NaN, infinity, `-0` | IEEE 754 | SPEC Types | yes | [floats](../crates/amy_cli/tests/cases/floats.amy), [whole_floats](../crates/amy_cli/tests/cases/whole_floats.amy) | pass | pass | pass | pass | as expected |
| V12 | float `%` | sign of the left side, as in C and JS | not documented | yes | [audit_values](../crates/amy_cli/tests/cases/audit_values.amy) | pass | pass | pass | pass | as in JS |
| V13 | unary `-`, `!`, `~` | as in JS, at the type of the operand | SPEC Operators | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy), [audit_values](../crates/amy_cli/tests/cases/audit_values.amy) | pass | pass | pass | fixed | Was: `-x` of a constant with the smallest number did not compile; now wraps like a variable |
| V14 | `& \| ^` on every width | bitwise | SPEC Operators | yes | [byte_masks](../crates/amy_cli/tests/cases/byte_masks.amy), [integers.rs](../crates/amy_cli/tests/integers.rs) | pass | pass | pass | pass | as expected |
| V15 | `<<` and `>>` with an amount past the width | modulo the width; `>>` keeps the sign | SPEC Operators | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| V16 | `checkedAdd/Sub/Mul` | `null` without room | SPEC Operators | yes | [integers](../crates/amy_cli/tests/cases/integers.amy), [integers.rs](../crates/amy_cli/tests/integers.rs) | pass | pass | pass | pass | as expected |
| V17 | `saturatingAdd/Sub/Mul` | stop at the end of the type | SPEC Operators | yes | [integers](../crates/amy_cli/tests/cases/integers.amy), [integers.rs](../crates/amy_cli/tests/integers.rs) | pass | pass | pass | pass | as expected |
| V18 | `countOnes`, `rotateLeft`, `rotateRight`, `leadingZeros`, `trailingZeros` | as in Rust; the width of the type for 0 | SPEC Operators | yes | [integers](../crates/amy_cli/tests/cases/integers.amy), [integers.rs](../crates/amy_cli/tests/integers.rs) | pass | pass | pass | pass | as expected |
| V19 | implicit widening | only where every value survives | SPEC Types | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| V20 | implicit narrowing | rejected with a hint at `as` | SPEC Types | yes | [fail_mismatch](../crates/amy_cli/tests/cases/fail_mismatch.amy) | pass | - | - | pass | as expected |
| V21 | `as` between integers | keeps the low bits | SPEC Types | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| V22 | `as` float to integer | nearest that fits, NaN is 0 | SPEC Types | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| V23 | `as` `bool`, enum to number | 0 or 1; the member's number | SPEC Types, Enums | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy), [enums](../crates/amy_cli/tests/cases/enums.amy) | pass | pass | pass | pass | as expected |
| V24 | `as` between text and number | rejected | not documented | left out on purpose | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | as expected |
| V25 | mixed operand types | rejected; a literal takes the other side's type | SPEC Operators | yes | [fail_mismatch](../crates/amy_cli/tests/cases/fail_mismatch.amy), [fail_literal_byte](../crates/amy_cli/tests/cases/fail_literal_byte.amy) | pass | - | - | fixed | Was: SPEC said that both types have to be the same. Corrected: one that fits into the other converts |
| V26 | precedence and associativity | as in JS | SPEC Operators | yes | [parse.rs](../crates/amy_parser/src/parse.rs) | pass | - | - | pass | as expected |
| V27 | `===`/`!==` same as `==`/`!=` | same result | SPEC Operators | yes | [audit_values](../crates/amy_cli/tests/cases/audit_values.amy) | pass | pass | pass | pass | as expected |
| V28 | text `==`, `<` | by bytes; prefix is smaller | SPEC Operators | yes | [same_texts](../crates/amy_cli/tests/cases/same_texts.amy), [sort](../crates/amy_cli/tests/cases/sort.amy) | pass | pass | pass | pass | as expected |
| V29 | struct, array, tuple, union, `T \| null` `==` | by contents | SPEC Operators | yes | [whole_compare](../crates/amy_cli/tests/cases/whole_compare.amy) | pass | pass | pass | pass | as expected |
| V30 | `==` on maps and functions | rejected | SPEC Operators | yes | [fail_whole_map_compare](../crates/amy_cli/tests/cases/fail_whole_map_compare.amy), [fail_whole_function](../crates/amy_cli/tests/cases/fail_whole_function.amy) | pass | - | - | pass | as expected |
| V31 | evaluation order of operands, arguments, indexes | left to right, each once | not documented (JS) | yes | [audit_values](../crates/amy_cli/tests/cases/audit_values.amy) | pass | pass | pass | pass | as expected |
| V32 | compound assignment evaluates its place once | one call for `xs[f()] += 1` | not documented (JS) | yes | [audit_values](../crates/amy_cli/tests/cases/audit_values.amy) | pass | pass | pass | pass | as expected |
| V33 | all compound assignments `+= -= *= /= %= &= \|= ^= <<= >>=` | as the operator | SPEC Operators | yes | [audit_values](../crates/amy_cli/tests/cases/audit_values.amy) | pass | pass | pass | pass | as expected |
| V34 | `++`, `--` as statements | change by one | SPEC Operators | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| V35 | assignment or `++` used as a value | rejected | not documented | left out on purpose | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | as expected |
| V36 | `let` can be reassigned, `const` cannot | rejected with a hint at `let` | SPEC Variables | yes | [fail_const](../crates/amy_cli/tests/cases/fail_const.amy) | pass | - | - | pass | as expected |
| V37 | change inside a `const` array | allowed | SPEC Variables | yes | [implied_mut](../crates/amy_cli/tests/cases/implied_mut.amy) | pass | pass | pass | pass | as expected |
| V38 | block scope and shadowing | inner name ends with its block | not documented (JS) | yes | [enums](../crates/amy_cli/tests/cases/enums.amy), [fail_scope](../crates/amy_cli/tests/cases/fail_scope.amy) | pass | pass | pass | pass | as expected |
| V39 | same name twice in one block | rejected | not documented (JS) | yes | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | fixed | Was: accepted; a `let` with the name of a constant was even left out of the program. Rejected now |
| V40 | use before declaration | rejected | not documented | yes | [fail_undefined](../crates/amy_cli/tests/cases/fail_undefined.amy) | pass | - | - | pass | as expected |
| V41 | destructuring of structs, tuples, fixed arrays, nested, `_` | names borrow, move or change the parts | SPEC Taking values apart | yes | [destructuring](../crates/amy_cli/tests/cases/destructuring.amy) | pass | pass | pass | pass | as expected |
| V42 | default, rest, hole or parameter pattern | rejected with a hint | SPEC Taking values apart | yes | [fail_pattern_default](../crates/amy_cli/tests/cases/fail_pattern_default.amy), [fail_pattern_rest](../crates/amy_cli/tests/cases/fail_pattern_rest.amy), [fail_pattern_hole](../crates/amy_cli/tests/cases/fail_pattern_hole.amy), [fail_pattern_parameter](../crates/amy_cli/tests/cases/fail_pattern_parameter.amy) | pass | - | - | pass | as expected |
| V43 | swap by `[a, b] = [b, a]` | assignment to a pattern does not exist | not documented | left out on purpose | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51 |
| V44 | constant tables | shared, read-only | SPEC Variables | yes | [tables](../crates/amy_cli/tests/cases/tables.amy), [tables_unions](../crates/amy_cli/tests/cases/tables_unions.amy), [fail_table_changed](../crates/amy_cli/tests/cases/fail_table_changed.amy) | pass | pass | pass | pass | as expected |
| V45 | constants made by functions | computed by the compiler, same result as at run time | SPEC Constants made by functions | yes | [constant_functions](../crates/amy_cli/tests/cases/constant_functions.amy), [constants.rs](../crates/amy_cli/tests/constants.rs) | pass | pass | pass | pass | as expected |
| V46 | `**`, `>>>`, `&&=`, `\|\|=`, `??=`, comma, `typeof`, `void`, `delete` | do not exist | skill "What to write instead" | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | the comma operator, `void` and `delete` too; #51 |
| V47 | spread in arrays and objects | does not exist | skill "Does not exist" | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51 |
| V48 | `abs`, `min`, `max` of whole numbers | as in Rust; `abs` of the smallest wraps around | SPEC Operators | yes | [integers](../crates/amy_cli/tests/cases/integers.amy) | pass | pass | pass | pass | as expected |

### Conditions and control flow

| | Feature | Expected | Source | In Amy | Tests | `-O3` | Sanitized | `amy test` | Result | Observed, issue |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| C1 | `if`, `else if`, `else`, both ways | only the taken branch runs | SPEC Control flow | yes | [audit_control](../crates/amy_cli/tests/cases/audit_control.amy) | pass | pass | pass | pass | as expected |
| C2 | nested `if` with dangling `else` | belongs to the nearest `if` | not documented (JS) | yes | [audit_control](../crates/amy_cli/tests/cases/audit_control.amy) | pass | pass | pass | pass | as expected |
| C3 | condition that is not a `bool` | rejected | SPEC Operators | yes | [fail_condition](../crates/amy_cli/tests/cases/fail_condition.amy) | pass | - | - | pass | as expected |
| C4 | `?:`, nested, with side effects | right to left; only one side runs | SPEC Operators | yes | [audit_control](../crates/amy_cli/tests/cases/audit_control.amy) | pass | pass | pass | pass | as expected |
| C5 | `&&`, `\|\|` short-circuit side effects | right side only runs if needed | SPEC Operators | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| C6 | `??` | right side only runs for `null` | SPEC Operators | yes | [coalesce_owned](../crates/amy_cli/tests/cases/coalesce_owned.amy) | pass | pass | pass | pass | a new value after a borrowed one is rejected, see the first gap below |
| C7 | mixing `??` with `\|\|` | binds weaker; no parentheses needed, unlike JS | not documented | yes | [audit_values](../crates/amy_cli/tests/cases/audit_values.amy) | pass | pass | pass | pass | as expected |
| C8 | null narrowing by `if`, `else`, early `return`, `&&`, `\|\|`, `!`, `?:` | value usable where it is known | SPEC Null | yes | [nullable](../crates/amy_cli/tests/cases/nullable.amy) | pass | pass | pass | pass | as expected |
| C9 | narrowing in and after loops | ends when assigned; holds after `while (x == null)` | SPEC Null | yes | [nullable](../crates/amy_cli/tests/cases/nullable.amy), [fail_nullable_loop](../crates/amy_cli/tests/cases/fail_nullable_loop.amy), [fail_nullable_after_loop](../crates/amy_cli/tests/cases/fail_nullable_after_loop.amy) | pass | pass | pass | pass | as expected |
| C10 | narrowing ends by assignment and by `mut` | rejected afterwards | SPEC Null | yes | [fail_nullable_assigned](../crates/amy_cli/tests/cases/fail_nullable_assigned.amy), [fail_nullable_mut](../crates/amy_cli/tests/cases/fail_nullable_mut.amy) | pass | - | - | pass | as expected |
| C11 | narrowing of a field | as for a variable, until something may change it | SPEC Null | yes | [nullable_field](../crates/amy_cli/tests/cases/nullable_field.amy), [fail_nullable_field](../crates/amy_cli/tests/cases/fail_nullable_field.amy), [fail_nullable_field_borrowed](../crates/amy_cli/tests/cases/fail_nullable_field_borrowed.amy) | pass | pass | pass | pass | as expected |
| C12 | `while` with zero, one, many rounds | as in JS | SPEC Control flow | yes | [audit_control](../crates/amy_cli/tests/cases/audit_control.amy) | pass | pass | pass | pass | as expected |
| C13 | `for (;;)`, parts left out, several forms of step | as in JS | SPEC Control flow | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| C14 | `for..of` over empty, one, many items | in order | SPEC Arrays | yes | [arrays](../crates/amy_cli/tests/cases/arrays.amy) | pass | pass | pass | pass | as expected |
| C15 | `for (mut x of xs)` | changes the items | SPEC Arrays | yes | [arrays](../crates/amy_cli/tests/cases/arrays.amy) | pass | pass | pass | pass | as expected |
| C16 | `for..of` over text | not possible; loop over `bytes()` | not documented | left out on purpose | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | as expected |
| C17 | `for..in` over struct fields | name and value of every field | SPEC Control flow | yes | [for_in](../crates/amy_cli/tests/cases/for_in.amy) | pass | pass | pass | pass | as expected |
| C18 | `break`, `continue` in `for..in` | rejected for now | SPEC Control flow | missing | [fail_for_in_break](../crates/amy_cli/tests/cases/fail_for_in_break.amy) | pass | - | - | pass | as expected |
| C19 | `break` and `continue` in nested loops | act on the innermost loop, or on the one with the label | SPEC Control flow | yes; labels built with #168 (L13) | [audit_control](../crates/amy_cli/tests/cases/audit_control.amy), [loop_labels](../crates/amy_cli/tests/cases/loop_labels.amy) | pass | pass | pass | pass | as expected |
| C20 | `continue` in `for (;;)` runs the step | as in JS | not documented (JS) | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| C21 | `return` from inside nested loops | leaves the function, frees what it owns | SPEC Control flow | yes | [arrays](../crates/amy_cli/tests/cases/arrays.amy), [partial_moves](../crates/amy_cli/tests/cases/partial_moves.amy) | pass | pass | pass | pass | as expected |
| C22 | `break` outside a loop | rejected | not documented | yes | [fail_break](../crates/amy_cli/tests/cases/fail_break.amy) | pass | - | - | pass | as expected |
| C23 | function without `return` on some path | rejected | not documented | yes | [fail_missing_return](../crates/amy_cli/tests/cases/fail_missing_return.amy) | pass | - | - | pass | as expected |
| C24 | code after `return`, `break`, `throw`, `panic` | allowed or rejected, never run | not documented | yes | [audit_control](../crates/amy_cli/tests/cases/audit_control.amy) | pass | pass | pass | pass | allowed, never runs |
| C25 | infinite loop without `break` as the last statement | needs no `return` | not documented | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| C26 | `do..while`, `var`, `for await`, `with` | do not exist | skill "What to write instead" | left out on purpose | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51 |

### Switch

| | Feature | Expected | Source | In Amy | Tests | `-O3` | Sanitized | `amy test` | Result | Observed, issue |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| S1 | on integers, first match, no fallthrough | one body runs | SPEC Control flow | yes | [audit_switch](../crates/amy_cli/tests/cases/audit_switch.amy) | pass | pass | pass | pass | as expected |
| S2 | on text | by contents | SPEC Control flow | yes | [audit_switch](../crates/amy_cli/tests/cases/audit_switch.amy) | pass | pass | pass | pass | as expected |
| S3 | on `bool` | both cases are enough, no `default` | SPEC Control flow | yes | [audit_switch](../crates/amy_cli/tests/cases/audit_switch.amy) | pass | pass | pass | pass | as expected |
| S4 | on an enum, exhaustive without `default` | function may end with it | SPEC Control flow | yes | [audit_switch](../crates/amy_cli/tests/cases/audit_switch.amy) | pass | pass | pass | pass | as expected |
| S5 | on a union | narrows in each case | SPEC One of several types | yes | [unions](../crates/amy_cli/tests/cases/unions.amy) | pass | pass | pass | pass | as expected |
| S6 | on `T \| null` | `case null`; narrowed elsewhere | SPEC Control flow | yes | [patterns](../crates/amy_cli/tests/cases/patterns.amy) | pass | pass | pass | pass | as expected |
| S7 | on a float, `NaN`, `-0` | by `==`: `NaN` fits nothing | not documented | yes | [audit_switch](../crates/amy_cli/tests/cases/audit_switch.amy) | pass | pass | pass | pass | as expected |
| S8 | several `case` with one body | any of them; can name parts if all name the same | SPEC Control flow | yes; names built with #168 (L5) | [audit_switch](../crates/amy_cli/tests/cases/audit_switch.amy), [patterns_shared](../crates/amy_cli/tests/cases/patterns_shared.amy) | pass | pass | pass | pass | as expected |
| S9 | `default` in the middle or first | still tried last | not documented | yes | [audit_switch](../crates/amy_cli/tests/cases/audit_switch.amy) | pass | pass | pass | pass | as expected |
| S10 | case values that are constants or expressions | compared in order | SPEC Control flow | yes | [patterns](../crates/amy_cli/tests/cases/patterns.amy) | pass | pass | pass | pass | as expected |
| S11 | patterns: struct, nested, tuple, text, number, `null`, `_` | as described | SPEC Control flow | yes | [patterns](../crates/amy_cli/tests/cases/patterns.amy) | pass | pass | pass | pass | as expected |
| S12 | guard `if (...)` | tries the next case when false; does not count for completeness | SPEC Control flow | yes | [patterns](../crates/amy_cli/tests/cases/patterns.amy) | pass | pass | pass | pass | as expected |
| S13 | missing cases | rejected, names what is missing | SPEC Control flow | yes | [fail_switch](../crates/amy_cli/tests/cases/fail_switch.amy), [fail_patterns](../crates/amy_cli/tests/cases/fail_patterns.amy) | pass | - | - | pass | as expected |
| S14 | same case twice, unreachable case | rejected | SPEC Control flow | yes | [fail_patterns](../crates/amy_cli/tests/cases/fail_patterns.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | fixed | Was: accepted for numbers and texts. Rejected now |
| S15 | nested `switch`, inner `break` | leaves only the inner case | not documented | yes | [audit_switch](../crates/amy_cli/tests/cases/audit_switch.amy) | pass | pass | pass | pass | as expected |
| S16 | `continue` in a `switch` in a loop | next round | SPEC Control flow | yes | [loops_in_versions](../crates/amy_cli/tests/cases/loops_in_versions.amy) | pass | pass | pass | pass | as expected |
| S17 | `break` before the end of a case | rejected with a hint | SPEC Control flow | yes | [fail_switch_break](../crates/amy_cli/tests/cases/fail_switch_break.amy) | pass | - | - | pass | as expected |
| S18 | `return` of every case | no `return` needed after it | SPEC Control flow | yes | [audit_switch](../crates/amy_cli/tests/cases/audit_switch.amy) | pass | pass | pass | pass | as expected |
| S19 | subject evaluated once | one call | not documented (JS) | yes | [audit_switch](../crates/amy_cli/tests/cases/audit_switch.amy) | pass | pass | pass | pass | as expected |
| S20 | variables declared in a case | own scope per case, unlike JS | not documented | yes | [audit_switch](../crates/amy_cli/tests/cases/audit_switch.amy) | pass | pass | pass | pass | as expected |
| S21 | empty `switch`, only `default` | runs `default` | not documented | yes | [audit_switch](../crates/amy_cli/tests/cases/audit_switch.amy) | pass | pass | pass | pass | as expected |
| S22 | `switch` as an expression | does not exist | not documented | left out on purpose | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51 |

### Functions

| | Feature | Expected | Source | In Amy | Tests | `-O3` | Sanitized | `amy test` | Result | Observed, issue |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| F1 | parameters, result, inferred result type | as declared | SPEC Functions | yes | [scalars](../crates/amy_cli/tests/cases/scalars.amy) | pass | pass | pass | pass | as expected |
| F2 | call before the declaration, mutual recursion | works | not documented (JS) | yes | [audit_functions](../crates/amy_cli/tests/cases/audit_functions.amy) | pass | pass | pass | pass | as expected |
| F3 | recursion needs a result type | rejected without | SPEC Functions | yes | [fail_recursive_inference](../crates/amy_cli/tests/cases/fail_recursive_inference.amy) | pass | - | - | pass | as expected |
| F4 | default parameters | fill in from the end | SPEC Functions | yes | [defaults](../crates/amy_cli/tests/cases/defaults.amy), [fail_default_order](../crates/amy_cli/tests/cases/fail_default_order.amy) | pass | pass | pass | pass | as expected |
| F5 | wrong number or type of arguments | rejected at the argument | SPEC Functions | yes | [fail_default_count](../crates/amy_cli/tests/cases/fail_default_count.amy), [fail_mismatch](../crates/amy_cli/tests/cases/fail_mismatch.amy) | pass | - | - | pass | as expected |
| F6 | `mut` parameters of numbers, text, arrays | caller sees the change, has to write `mut` | SPEC Functions | yes | [implied_mut](../crates/amy_cli/tests/cases/implied_mut.amy), [fail_mut_argument](../crates/amy_cli/tests/cases/fail_mut_argument.amy) | pass | pass | pass | pass | as expected |
| F7 | `own` parameters | caller loses the value | SPEC Functions | yes | [ownership](../crates/amy_cli/tests/cases/ownership.amy), [fail_own_use_after_move](../crates/amy_cli/tests/cases/fail_own_use_after_move.amy) | pass | pass | pass | pass | as expected |
| F8 | passing the same variable twice, one changes | rejected | SPEC Functions | yes | [fail_own_mut_twice](../crates/amy_cli/tests/cases/fail_own_mut_twice.amy), [fail_implied_twice](../crates/amy_cli/tests/cases/fail_implied_twice.amy) | pass | - | - | pass | as expected |
| F9 | generic functions, inferred and explicit type arguments | compiled per type | SPEC Functions | yes | [generics](../crates/amy_cli/tests/cases/generics.amy), [fail_generic_infer](../crates/amy_cli/tests/cases/fail_generic_infer.amy) | pass | pass | pass | pass | as expected |
| F10 | endless generic instantiation | rejected, no hang | not documented | yes | [fail_generic_endless](../crates/amy_cli/tests/cases/fail_generic_endless.amy), [fail_generic_doubling](../crates/amy_cli/tests/cases/fail_generic_doubling.amy), [fail_generic_fan](../crates/amy_cli/tests/cases/fail_generic_fan.amy) | pass | - | - | pass | as expected |
| F11 | arrow functions as arguments, all shapes | reads and changes variables around it | SPEC Functions as arguments | yes | [closures](../crates/amy_cli/tests/cases/closures.amy), [closures_nested](../crates/amy_cli/tests/cases/closures_nested.amy) | pass | pass | pass | pass | as expected |
| F12 | arrow with fewer parameters | allowed | SPEC Functions as arguments | yes | [array_methods](../crates/amy_cli/tests/cases/array_methods.amy), [fail_closure_too_many](../crates/amy_cli/tests/cases/fail_closure_too_many.amy) | pass | pass | pass | pass | as expected |
| F13 | function declared inside a function (`function f() {}`) | does not exist; clear message | skill "What to write instead" | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51 |
| F14 | named arrow inside a function, called several times | borrows until its last call | SPEC Functions as arguments | yes | [functions_named](../crates/amy_cli/tests/cases/functions_named.amy) | pass | pass | pass | pass | as expected |
| F15 | nested arrows three deep, each changing outer state | all changes visible | not documented | yes | [closures_nested](../crates/amy_cli/tests/cases/closures_nested.amy), [audit_functions](../crates/amy_cli/tests/cases/audit_functions.amy) | pass | pass | pass | pass | as expected |
| F16 | recursive arrow | not possible, clear message | skill "What to write instead" | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | a function at the top level can call itself; #51 |
| F17 | visibility: inner arrow not visible outside its block | rejected | not documented (JS) | yes | [audit_functions](../crates/amy_cli/tests/cases/audit_functions.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | pass | pass | pass | as expected |
| F18 | variable changed while an arrow that uses it is alive | rejected | SPEC Functions as arguments | yes | [fail_closure_read_while_changed](../crates/amy_cli/tests/cases/fail_closure_read_while_changed.amy) | pass | - | - | pass | as expected |
| F19 | kept functions: field, array, `let`, result | own copies of what they use | SPEC Functions that are kept | yes | [functions_kept](../crates/amy_cli/tests/cases/functions_kept.amy) | pass | pass | pass | fixed | Was: SPEC did not say that a borrowed text cannot be kept. It does now |
| F20 | kept function in loop | each round its own `i` | SPEC Functions that are kept | yes | [audit_functions](../crates/amy_cli/tests/cases/audit_functions.amy) | pass | pass | pass | pass | as expected |
| F21 | kept function changing what it took | rejected | SPEC Functions that are kept | yes | [fail_functions_counter](../crates/amy_cli/tests/cases/fail_functions_counter.amy) | pass | - | - | pass | as expected |
| F22 | returning a function that borrows a local | rejected | SPEC Functions that are kept | yes | [fail_functions_borrowed_kept](../crates/amy_cli/tests/cases/fail_functions_borrowed_kept.amy) | pass | - | - | pass | as expected |
| F23 | passing a declared function by name | works, also for methods of the library | SPEC Functions as arguments | yes | [functions_kept](../crates/amy_cli/tests/cases/functions_kept.amy) | pass | pass | pass | pass | as expected |
| F24 | functions compared with `==` | rejected | SPEC Functions that are kept | yes | [fail_functions_compare](../crates/amy_cli/tests/cases/fail_functions_compare.amy) | pass | - | - | pass | as expected |
| F25 | block after a call | becomes the function argument | SPEC Functions as arguments | yes | [block_after_call](../crates/amy_cli/tests/cases/block_after_call.amy), [fail_block_function](../crates/amy_cli/tests/cases/fail_block_function.amy) | pass | pass | pass | pass | as expected |
| F26 | functions using a `let` outside | rejected, clear message | SPEC Variables | yes | [fail_constant_functions](../crates/amy_cli/tests/cases/fail_constant_functions.amy) | pass | - | - | pass | as expected |
| F27 | methods: `this`, `mut`, `own`, `static`, `new` | as described | SPEC Structs | yes | [structs](../crates/amy_cli/tests/cases/structs.amy), [ownership](../crates/amy_cli/tests/cases/ownership.amy) | pass | pass | pass | pass | as expected |
| F28 | `extend` on numbers, text, arrays, generics | adds methods | SPEC Structs | yes | [generics](../crates/amy_cli/tests/cases/generics.amy), [interfaces](../crates/amy_cli/tests/cases/interfaces.amy), [audit_types](../crates/amy_cli/tests/cases/audit_types.amy) | pass | pass | pass | fixed | Was: had no effect on an enum. Works now |
| F29 | method and field with the same name | clear rule | not documented | yes | [audit_functions](../crates/amy_cli/tests/cases/audit_functions.amy) | pass | pass | pass | pass | `a.name()` is the method, `a.name` the field |
| F30 | two `extend` with the same method | rejected | not documented | yes | [audit_types](../crates/amy_cli/tests/cases/audit_types.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | pass | pass | fixed | Was: accepted, also from two files, and the first one ran everywhere. Rejected now |
| F31 | overloads by parameter types | do not exist | not documented | left out on purpose | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | as expected |
| F32 | rest parameters, `arguments`, `call`/`apply`/`bind` | do not exist | SPEC Taking values apart | left out on purpose | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51 |
| F33 | generators: `yield`, `yield*`, early exit | run in the loop | SPEC Generators | yes | [generators](../crates/amy_cli/tests/cases/generators.amy), [generators_leave](../crates/amy_cli/tests/cases/generators_leave.amy), [generators_cleanup](../crates/amy_cli/tests/cases/generators_cleanup.amy) | pass | pass | pass | pass | as expected |
| F34 | generator kept in a variable | rejected | SPEC Generators | yes | [fail_generator_unused](../crates/amy_cli/tests/cases/fail_generator_unused.amy) | pass | - | - | pass | as expected |
| F35 | deep recursion | report "Too many calls", exit 101 | SPEC Reports | yes | [failures.rs](../crates/amy_cli/tests/failures.rs) | pass | - | - | pass | as expected |
| F36 | two functions with one name | rejected | not documented (differs from JS) | yes | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | fixed | Was: functions were rejected, but not two parameters or type parameters with one name. All are now |
| F37 | parameter named like a function or type | shadows it | not documented | yes | [audit_functions](../crates/amy_cli/tests/cases/audit_functions.amy) | pass | pass | pass | pass | as expected |

### Strings

| | Feature | Expected | Source | In Amy | Tests | `-O3` | Sanitized | `amy test` | Result | Observed, issue |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| T1 | quotes `"`, `'`, templates, nested templates | same text | SPEC Strings | yes | [strings](../crates/amy_cli/tests/cases/strings.amy), [lex.rs](../crates/amy_parser/src/lex.rs) | pass | pass | pass | pass | as expected |
| T2 | escapes `\n \r \t \0 \\ \" \' \x \u{}` | as described | SPEC Strings | yes | [escapes](../crates/amy_cli/tests/cases/escapes.amy), [fail_escape_hex](../crates/amy_cli/tests/cases/fail_escape_hex.amy) | pass | pass | pass | pass | as expected |
| T3 | `\uXXXX`, `\b`, `\v`, `\f`, line continuation | rejected: unknown escape | SPEC Strings | left out on purpose | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | `\u{41}` is there |
| T4 | template over several lines | keeps line breaks | not documented (JS) | yes | [enums](../crates/amy_cli/tests/cases/enums.amy) | pass | pass | pass | pass | as expected |
| T5 | `length`, `s[i]` on multibyte text | bytes, `u8` | SPEC Strings | yes | [strings](../crates/amy_cli/tests/cases/strings.amy) | pass | pass | pass | pass | as expected |
| T6 | `s[i]` out of bounds | panic | SPEC Strings | yes | [short_texts](../crates/amy_cli/tests/cases/short_texts.amy) | pass | pass | pass | pass | as expected |
| T7 | assigning `s[i]` | rejected | SPEC Strings | yes | [fail_private_string](../crates/amy_cli/tests/cases/fail_private_string.amy) | pass | - | - | pass | as expected |
| T8 | `+` with numbers, `bool`, arrays, `null` | text of the value | SPEC Strings | yes | [strings](../crates/amy_cli/tests/cases/strings.amy), [text_of_array_and_text](../crates/amy_cli/tests/cases/text_of_array_and_text.amy) | pass | pass | pass | pass | as expected |
| T9 | `+=`, `push` | append in place | SPEC Strings | yes | [strings](../crates/amy_cli/tests/cases/strings.amy) | pass | pass | pass | pass | as expected |
| T10 | `push` or `+=` of itself | doubles the text | not documented | yes | [short_texts](../crates/amy_cli/tests/cases/short_texts.amy) | pass | pass | pass | pass | as expected |
| T11 | `slice` at 0, middle, end, empty | borrows | SPEC Strings | yes | [strings](../crates/amy_cli/tests/cases/strings.amy) | pass | pass | pass | pass | as expected |
| T12 | `slice` out of range or reversed | panic | SPEC Strings | yes | [panic_slice](../crates/amy_cli/tests/cases/panic_slice.amy) | pass | pass | pass | pass | as expected |
| T13 | `slice` inside a character | gives bytes that are no text; no crash | not documented | yes | [audit_text](../crates/amy_cli/tests/cases/audit_text.amy) | pass | pass | pass | pass | half a character, printed as it is |
| T14 | `bytes()` | borrowed `u8[]` | SPEC Strings | yes | [strings](../crates/amy_cli/tests/cases/strings.amy) | pass | pass | pass | pass | as expected |
| T15 | `indexOf` first, last, repeated, absent | first place or `null` | SPEC Strings | yes | [text](../crates/amy_cli/tests/cases/text.amy), [text_search](../crates/amy_cli/tests/cases/text_search.amy), [audit_text](../crates/amy_cli/tests/cases/audit_text.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | pass | pass | pass | as expected |
| T16 | `indexOf` with an empty part, empty text | the start position | not documented | yes | [text](../crates/amy_cli/tests/cases/text.amy) | pass | pass | pass | pass | as expected |
| T17 | `indexOf` with start at 0, middle, on the match, after the last, at `length` | from there on | SPEC Strings | yes | [text](../crates/amy_cli/tests/cases/text.amy) | pass | pass | pass | pass | as expected |
| T18 | `indexOf` with a start that is negative or past the end | defined, no crash | not documented | yes | [audit_text](../crates/amy_cli/tests/cases/audit_text.amy), [panic_search_start](../crates/amy_cli/tests/cases/panic_search_start.amy) | pass | pass | pass | fixed | Was: past the end was a panic, unlike in arrays. Now `null`; before the start is a panic |
| T19 | `indexOf` on multibyte text | byte offset | SPEC Strings | yes | [audit_text](../crates/amy_cli/tests/cases/audit_text.amy) | pass | pass | pass | pass | as expected |
| T20 | `includes`, `startsWith`, `endsWith` with empty and longer parts | `true` for empty, `false` for longer | SPEC Strings | yes | [text](../crates/amy_cli/tests/cases/text.amy) | pass | pass | pass | pass | as expected |
| T21 | `split` with one, several bytes, none found, at the ends, empty text | like JS | SPEC Strings | yes | [text](../crates/amy_cli/tests/cases/text.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | pass | pass | pass | as expected |
| T22 | `split("")` | panic | skill library.md | yes | [panic_split](../crates/amy_cli/tests/cases/panic_split.amy) | pass | pass | pass | pass | as expected |
| T23 | `replaceAll` none, many, overlapping, by longer, by empty | left to right | SPEC Strings | yes | [text](../crates/amy_cli/tests/cases/text.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | pass | pass | pass | as expected |
| T24 | `replaceAll` with an empty part | defined | not documented | yes | [panic_replace_empty](../crates/amy_cli/tests/cases/panic_replace_empty.amy) | pass | pass | pass | pass | panic |
| T25 | `repeat` 0, 1, many, negative | new text; negative defined | SPEC Strings | yes | [text](../crates/amy_cli/tests/cases/text.amy) | pass | pass | pass | pass | as expected |
| T26 | `trim`, `trimStart`, `trimEnd` | spaces, tabs, line breaks | SPEC Strings | yes | [text](../crates/amy_cli/tests/cases/text.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | pass | pass | pass | as expected |
| T27 | `clone`, `clear` | copy; empty with room kept | SPEC Strings | yes | [short_texts](../crates/amy_cli/tests/cases/short_texts.amy) | pass | pass | pass | pass | as expected |
| T28 | `toString` on every printable type | what `print` writes | SPEC Standard library | yes | [strings](../crates/amy_cli/tests/cases/strings.amy), [whole_numbers](../crates/amy_cli/tests/cases/whole_numbers.amy) | pass | pass | pass | pass | as expected |
| T29 | short (≤ 23 bytes) and long texts behave the same | same results | internal | yes | [short_texts](../crates/amy_cli/tests/cases/short_texts.amy), [short_texts_in_loops](../crates/amy_cli/tests/cases/short_texts_in_loops.amy) | pass | pass | pass | pass | as expected |
| T30 | `parseInt` valid, signs, limits, empty, spaces, overflow, garbage | number or `null` | SPEC Strings | yes | [parse_numbers](../crates/amy_cli/tests/cases/parse_numbers.amy) | pass | pass | pass | pass | as expected |
| T31 | `parseFloat` valid, exponent, `inf`, `nan`, garbage | number or `null` | SPEC Strings | yes | [parse_numbers](../crates/amy_cli/tests/cases/parse_numbers.amy), [floats.rs](../crates/amy_cli/tests/floats.rs) | pass | pass | pass | pass | as expected |
| T32 | `charAt`, `charCodeAt`, `concat`, `at`, `substring` | do not exist; clear message | skill library.md | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51 |
| T33 | iterating characters | `characters()`; U+FFFD for each bad byte | SPEC Strings | yes | [text](../crates/amy_cli/tests/cases/text.amy) | pass | pass | pass | pass | as expected |
| T34 | `lastIndexOf`, `slice(from)`, `replace`, `padStart`, `padEnd`, `toUpperCase`, `toLowerCase` | as in JS, but counted in bytes, and only ASCII has cases | SPEC Strings | yes | [text](../crates/amy_cli/tests/cases/text.amy), [test.rs](../crates/amy_cli/tests/test.rs) | pass | pass | pass | pass | as expected |
| T35 | `parseInt` with a radix, `parseUnsigned`, `toString` with a radix | all numbers of an `i64` and a `u64`, or `null` | SPEC Strings | yes | [parse_numbers](../crates/amy_cli/tests/cases/parse_numbers.amy) | pass | pass | pass | pass | as expected |
| T36 | `toFixed` | the same digits as in JS | SPEC Strings | yes | [floats](../crates/amy_cli/tests/cases/floats.amy) | pass | pass | pass | pass | as expected |

### Arrays

| | Feature | Expected | Source | In Amy | Tests | `-O3` | Sanitized | `amy test` | Result | Observed, issue |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| A1 | literal, empty with a type, nested | as described | SPEC Arrays | yes | [arrays](../crates/amy_cli/tests/cases/arrays.amy) | pass | pass | pass | pass | as expected |
| A2 | empty literal without a type | rejected | SPEC Arrays | yes | [fail_null_untyped](../crates/amy_cli/tests/cases/fail_null_untyped.amy) | pass | - | - | pass | as expected |
| A3 | items of different types | rejected | SPEC Arrays | yes | [fail_array_mixed](../crates/amy_cli/tests/cases/fail_array_mixed.amy) | pass | - | - | pass | as expected |
| A4 | `xs[i]` read and write, first, last | the item | SPEC Arrays | yes | [arrays](../crates/amy_cli/tests/cases/arrays.amy) | pass | pass | pass | pass | as expected |
| A5 | `xs[i]` at -1 and `length` | panic with index and length | SPEC Arrays | yes | [panic_index](../crates/amy_cli/tests/cases/panic_index.amy), [panic_index_negative](../crates/amy_cli/tests/cases/panic_index_negative.amy) | pass | pass | pass | pass | as expected |
| A6 | `push`, `pop` to empty | `null` from an empty one | SPEC Arrays | yes | [arrays](../crates/amy_cli/tests/cases/arrays.amy), [nullable](../crates/amy_cli/tests/cases/nullable.amy) | pass | pass | pass | pass | as expected |
| A7 | `push` of its own item | copy or rejected, never freed memory | not documented | yes | [fail_push_self](../crates/amy_cli/tests/cases/fail_push_self.amy) | pass | - | - | pass | as expected |
| A8 | `at` 0, last, -1, `-length`, outside | item or `null` | SPEC Arrays | yes | [nullable](../crates/amy_cli/tests/cases/nullable.amy) | pass | pass | pass | pass | as expected |
| A9 | `slice` whole, part, empty; changes seen in the source | borrows | SPEC Arrays | yes | [arrays](../crates/amy_cli/tests/cases/arrays.amy) | pass | pass | pass | pass | as expected |
| A10 | `slice` out of range or reversed | panic | SPEC Arrays | yes | [panic_slice](../crates/amy_cli/tests/cases/panic_slice.amy) | pass | pass | pass | pass | as expected |
| A11 | `indexOf` first, last, repeated, absent (`null`) | first place | SPEC Arrays | yes | [text](../crates/amy_cli/tests/cases/text.amy), [whole_search](../crates/amy_cli/tests/cases/whole_search.amy) | pass | pass | pass | pass | right, but slower than Rust and Bun on numbers: #52 |
| A12 | `indexOf` in an empty array | `null` | SPEC Arrays | yes | [audit_arrays](../crates/amy_cli/tests/cases/audit_arrays.amy) | pass | pass | pass | pass | as expected |
| A13 | `indexOf` with start at the match, after it, at `length`, past the end, negative | from there on; defined, no crash | SPEC Arrays | yes | [text](../crates/amy_cli/tests/cases/text.amy), [audit_arrays](../crates/amy_cli/tests/cases/audit_arrays.amy), [panic_search_array_start](../crates/amy_cli/tests/cases/panic_search_array_start.amy) | pass | pass | pass | pass | past the end `null`, before the start a panic |
| A14 | `indexOf`, `includes` with `NaN` and `-0` | by `==` | not documented | yes | [audit_arrays](../crates/amy_cli/tests/cases/audit_arrays.amy) | pass | pass | pass | pass | as expected |
| A15 | `indexOf`, `includes` on text, structs, enums, `T \| null` | by contents | SPEC Arrays | yes | [whole_search](../crates/amy_cli/tests/cases/whole_search.amy) | pass | pass | pass | pass | as expected |
| A16 | `includes` | whether there is one | SPEC Arrays | yes | [text](../crates/amy_cli/tests/cases/text.amy) | pass | pass | pass | pass | as expected |
| A17 | `filter` empty, all, none, some; duplicates; order | keeps order and duplicates | SPEC Arrays | yes | [array_methods](../crates/amy_cli/tests/cases/array_methods.amy), [audit_arrays](../crates/amy_cli/tests/cases/audit_arrays.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | pass | pass | pass | as expected |
| A18 | `filter` calls its test once per item, in order, with the index | n calls | not documented (JS) | yes | [audit_arrays](../crates/amy_cli/tests/cases/audit_arrays.amy) | pass | pass | pass | pass | as expected |
| A19 | `filter` keeps the source, result is independent | copies | SPEC Arrays | yes | [audit_arrays](../crates/amy_cli/tests/cases/audit_arrays.amy) | pass | pass | pass | pass | as expected |
| A20 | `filter` with captures that change | visible afterwards | not documented (JS) | yes | [audit_arrays](../crates/amy_cli/tests/cases/audit_arrays.amy) | pass | pass | pass | pass | as expected |
| A21 | `filter` on items that own memory | rejected with a hint | SPEC Arrays | yes | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | as expected |
| A22 | `filter` with a test that does not return `bool` | rejected | SPEC Arrays | yes | [fail_callback_type](../crates/amy_cli/tests/cases/fail_callback_type.amy) | pass | - | - | pass | as expected |
| A23 | `map` to another type, with index | n results | SPEC Arrays | yes | [array_methods](../crates/amy_cli/tests/cases/array_methods.amy) | pass | pass | pass | pass | as expected |
| A24 | `forEach` with index | in order | SPEC Arrays | yes | [array_methods](../crates/amy_cli/tests/cases/array_methods.amy) | pass | pass | pass | pass | as expected |
| A25 | `reduce` empty, to another type, with index | `start` for an empty one | SPEC Arrays | yes | [array_methods](../crates/amy_cli/tests/cases/array_methods.amy) | pass | pass | pass | pass | as expected |
| A26 | `find`, `findIndex` first of several, none | item or place, or `null` | SPEC Arrays | yes | [array_methods](../crates/amy_cli/tests/cases/array_methods.amy) | pass | pass | pass | pass | as expected |
| A27 | `some`, `every` on empty; stop early | `false`, `true`; no more calls than needed | SPEC Arrays | yes | [array_methods](../crates/amy_cli/tests/cases/array_methods.amy) | pass | pass | pass | pass | as expected |
| A28 | `sort` numbers, text without function, stable, by field, empty, one | in place | SPEC Arrays | yes | [sort](../crates/amy_cli/tests/cases/sort.amy), [sort_random](../crates/amy_cli/tests/cases/sort_random.amy), [sort_parts](../crates/amy_cli/tests/cases/sort_parts.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | pass | pass | fixed | Was: nothing was sorted if `compare` returned an unsigned number. Rejected now |
| A29 | `sort` with an inconsistent compare function | some order, no crash, nothing lost | not documented | yes | [audit_arrays](../crates/amy_cli/tests/cases/audit_arrays.amy) | pass | pass | pass | pass | some order, nothing lost |
| A30 | `swap` same, first and last, outside | exchanged; panic outside | SPEC Arrays | yes | [arrays](../crates/amy_cli/tests/cases/arrays.amy) | pass | pass | pass | pass | as expected |
| A31 | `fill`, `clear`, `reserve`, `Array.withRoom` | as described | SPEC Arrays | yes | [array_fill](../crates/amy_cli/tests/cases/array_fill.amy), [short_texts](../crates/amy_cli/tests/cases/short_texts.amy) | pass | pass | pass | pass | as expected |
| A32 | `reserve`, `withRoom` with a negative or huge number | defined: nothing or a panic | not documented | yes | [audit_arrays](../crates/amy_cli/tests/cases/audit_arrays.amy), [generated.rs](../crates/amy_cli/tests/generated.rs) | pass | pass | pass | pass | negative: nothing; huge: panic |
| A33 | `join` default, own separator, empty, one, nested | text | SPEC Arrays | yes | [text](../crates/amy_cli/tests/cases/text.amy), [array_methods](../crates/amy_cli/tests/cases/array_methods.amy) | pass | pass | pass | pass | as expected |
| A34 | change while looping | rejected | SPEC Arrays | yes | [fail_array_push_in_loop](../crates/amy_cli/tests/cases/fail_array_push_in_loop.amy) | pass | - | - | pass | as expected |
| A35 | taking an item out by `let x = xs[0]` | rejected for owned items, copy for plain ones | SPEC Ownership | yes | [fail_array_move_item](../crates/amy_cli/tests/cases/fail_array_move_item.amy) | pass | - | - | pass | as expected |
| A36 | fixed arrays: zeros, bounds, methods, `==`, passing | as described | SPEC Arrays of a fixed length | yes | [fixed_array](../crates/amy_cli/tests/cases/fixed_array.amy), [fixed_array_owned](../crates/amy_cli/tests/cases/fixed_array_owned.amy), [fail_fixed_array_constant_index](../crates/amy_cli/tests/cases/fail_fixed_array_constant_index.amy) | pass | pass | pass | pass | as expected |
| A37 | chains `values().map().filter().take()` | one item at a time | SPEC Chains | yes | [lazy](../crates/amy_cli/tests/cases/lazy.amy), [lazy_steps](../crates/amy_cli/tests/cases/lazy_steps.amy) | pass | pass | pass | pass | as expected |
| A38 | `take(0)`, `take` negative, more than there is | nothing; all | SPEC Chains | yes | [audit_arrays](../crates/amy_cli/tests/cases/audit_arrays.amy) | pass | pass | pass | pass | as expected |
| A39 | `parallelMap` empty, one, many, error | order of the items; first error | SPEC Threads | yes | [parallel_map](../crates/amy_cli/tests/cases/parallel_map.amy), [threads.rs](../crates/amy_cli/tests/threads.rs) | pass | pass | pass | pass | as expected |
| A40 | `shift`, `unshift`, `splice`, `flat`, `flatMap`, `keys`, `entries`, `from` | do not exist; clear message | skill library.md | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51; `shift` says what to write |
| A41 | `insert`, `remove`, `truncate`, `reverse`, `keep`, also for items that own memory | in place; panic outside | SPEC Arrays | yes | [array_methods](../crates/amy_cli/tests/cases/array_methods.amy), [panic_insert](../crates/amy_cli/tests/cases/panic_insert.amy), [panic_remove](../crates/amy_cli/tests/cases/panic_remove.amy), [test.rs](../crates/amy_cli/tests/test.rs) | pass | pass | pass | pass | as expected |
| A42 | `concat`, `lastIndexOf`, `slice(from)` | copies of both; the last place or `null`; borrows | SPEC Arrays | yes | [array_methods](../crates/amy_cli/tests/cases/array_methods.amy) | pass | pass | pass | pass | as expected |

### Collections and user types

| | Feature | Expected | Source | In Amy | Tests | `-O3` | Sanitized | `amy test` | Result | Observed, issue |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| M1 | map: `set`, `get`, `has`, `delete`, `size`, `clear` | as in JS, `null` when missing | SPEC Maps | yes | [maps](../crates/amy_cli/tests/cases/maps.amy), [maps_random](../crates/amy_cli/tests/cases/maps_random.amy) | pass | pass | pass | pass | as expected |
| M2 | map: order after delete and set again | goes to the end | SPEC Maps | yes | [maps](../crates/amy_cli/tests/cases/maps.amy) | pass | pass | pass | pass | as expected |
| M3 | map: `getOrInsert`, changing a value in place | borrows the value | SPEC Maps | yes | [map_values](../crates/amy_cli/tests/cases/map_values.amy) | pass | pass | pass | pass | as expected |
| M4 | map: keys of text, integers, `bool`, enum, struct, array, tuple, union, `T \| null` | by `==` | SPEC Maps | yes | [whole_keys](../crates/amy_cli/tests/cases/whole_keys.amy), [whole_keys_random](../crates/amy_cli/tests/cases/whole_keys_random.amy) | pass | pass | pass | pass | as expected |
| M5 | map: float keys, keys with `drop` | rejected | SPEC Maps | yes | [fail_whole_key_float](../crates/amy_cli/tests/cases/fail_whole_key_float.amy), [fail_whole_key_drop](../crates/amy_cli/tests/cases/fail_whole_key_drop.amy) | pass | - | - | pass | as expected |
| M6 | map: loop, destructured entries, change while looping | in order; rejected | SPEC Maps | yes | [maps](../crates/amy_cli/tests/cases/maps.amy), [fail_map_changed_in_loop](../crates/amy_cli/tests/cases/fail_map_changed_in_loop.amy) | pass | pass | pass | pass | as expected |
| M7 | map: `m[k]`, `keys()`, `values()`, `entries()` | do not exist; clear message | skill library.md | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51 |
| M8 | map: values that own memory, replaced and deleted | freed once | SPEC Maps | yes | [maps_random](../crates/amy_cli/tests/cases/maps_random.amy), [map_values](../crates/amy_cli/tests/cases/map_values.amy) | pass | pass | pass | pass | as expected |
| M9 | map: printing an empty one, text keys, nested | readable text | not documented | yes | [maps](../crates/amy_cli/tests/cases/maps.amy) | pass | pass | pass | pass | as expected |
| M10 | struct: literal, shorthand, field defaults, missing and unknown field | as described | SPEC Structs | yes | [structs](../crates/amy_cli/tests/cases/structs.amy), [struct_defaults](../crates/amy_cli/tests/cases/struct_defaults.amy), [fail_struct_missing](../crates/amy_cli/tests/cases/fail_struct_missing.amy), [fail_struct_unknown_field](../crates/amy_cli/tests/cases/fail_struct_unknown_field.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | pass | pass | fixed | Was: a field, method or member written twice was accepted. Rejected now |
| M11 | struct: plain ones copy, owning ones move | per SPEC | SPEC Ownership | yes | [ownership](../crates/amy_cli/tests/cases/ownership.amy), [structs](../crates/amy_cli/tests/cases/structs.amy) | pass | pass | pass | pass | as expected |
| M12 | struct: private `_` fields and methods | only in their file | SPEC Structs | yes | [fail_private_field](../crates/amy_cli/tests/cases/fail_private_field.amy), [fail_private_method](../crates/amy_cli/tests/cases/fail_private_method.amy) | pass | - | - | pass | as expected |
| M13 | struct: recursive through `T \| null` and arrays | allowed; endless size rejected | SPEC Structs | yes | [recursive](../crates/amy_cli/tests/cases/recursive.amy), [fail_struct_endless](../crates/amy_cli/tests/cases/fail_struct_endless.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | pass | pass | fixed | Was: as the key of a map or in a fixed array, it crashed the compiler. Rejected now |
| M14 | struct: printing without `format` | rejected, names `format` or `inspect` | SPEC Structs | yes | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | as expected |
| M15 | struct: `format` used by `print`, templates, arrays | the text it makes | SPEC Structs | yes | [structs](../crates/amy_cli/tests/cases/structs.amy), [print_nested](../crates/amy_cli/tests/cases/print_nested.amy) | pass | pass | pass | pass | as expected |
| M16 | struct: generic, two parameters | per type | SPEC Structs | yes | [generics](../crates/amy_cli/tests/cases/generics.amy) | pass | pass | pass | pass | as expected |
| M17 | `ref struct` | borrows; cannot be kept | SPEC Structs that borrow | yes | [ref_struct](../crates/amy_cli/tests/cases/ref_struct.amy), [fail_ref_struct_array](../crates/amy_cli/tests/cases/fail_ref_struct_array.amy) | pass | pass | pass | pass | as expected |
| M18 | enum: compare, order, `as`, as index, in arrays and maps | numbers from 0 | SPEC Enums | yes | [enums](../crates/amy_cli/tests/cases/enums.amy), [whole_keys](../crates/amy_cli/tests/cases/whole_keys.amy) | pass | pass | pass | pass | as expected |
| M19 | enum: from a number, unknown member, mixing two enums | rejected | SPEC Enums | yes | [fail_enum_from_number](../crates/amy_cli/tests/cases/fail_enum_from_number.amy), [fail_enum_member](../crates/amy_cli/tests/cases/fail_enum_member.amy), [fail_enum_mixed](../crates/amy_cli/tests/cases/fail_enum_mixed.amy) | pass | - | - | pass | as expected |
| M20 | enum: members with values (`A = 5`, `A = "a"`) | do not exist; clear message | not documented | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | Was: a member written twice was accepted. Rejected now; #51 |
| M21 | enum: 256 members, 257 | allowed; rejected | SPEC Enums | yes | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | as expected |
| M22 | union: make, narrow by `switch` and `instanceof`, reassign | as described | SPEC One of several types | yes | [unions](../crates/amy_cli/tests/cases/unions.amy), [unions_in_use](../crates/amy_cli/tests/cases/unions_in_use.amy), [fail_union_changed](../crates/amy_cli/tests/cases/fail_union_changed.amy) | pass | pass | pass | pass | as expected |
| M23 | union: generic, recursive, nested, of numbers and text | as described | SPEC One of several types | yes | [unions](../crates/amy_cli/tests/cases/unions.amy), [tables_unions](../crates/amy_cli/tests/cases/tables_unions.amy) | pass | pass | pass | pass | as expected |
| M24 | union: methods that all members have | called on the union | SPEC One of several types | yes | [union_methods](../crates/amy_cli/tests/cases/union_methods.amy), [fail_union_method_missing](../crates/amy_cli/tests/cases/fail_union_method_missing.amy) | pass | pass | pass | pass | as expected |
| M25 | union: anonymous in a parameter | rejected with a hint | SPEC One of several types | left out on purpose | [fail_union_unnamed](../crates/amy_cli/tests/cases/fail_union_unnamed.amy) | pass | - | - | pass | as expected |
| M26 | union: text literal types (`"a" \| "b"`) | do not exist; clear message | skill "What to write instead" | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51 |
| M27 | type alias for one type (`type Id = i64`) | another name for that type | SPEC, "One of several types" | built with #65 (L11) | [type_names.amy](../crates/amy_cli/tests/cases/type_names.amy) | pass | - | - | pass | as expected |
| M28 | tuple: make, index, destructure, compare, print, key | like a struct | SPEC Tuples | yes | [tuples](../crates/amy_cli/tests/cases/tuples.amy), [fail_tuples](../crates/amy_cli/tests/cases/fail_tuples.amy) | pass | pass | pass | pass | as expected |
| M29 | interface: as a limit, checked body, `mut`, `own`, `throws` | as described | SPEC Interfaces | yes | [interfaces](../crates/amy_cli/tests/cases/interfaces.amy), [interface_changes](../crates/amy_cli/tests/cases/interface_changes.amy), [interface_errors](../crates/amy_cli/tests/cases/interface_errors.amy), [fail_interface_body](../crates/amy_cli/tests/cases/fail_interface_body.amy) | pass | pass | pass | pass | as expected |
| M30 | interface: as a type | rejected with a hint | SPEC Interfaces | left out on purpose | [fail_interface_use](../crates/amy_cli/tests/cases/fail_interface_use.amy) | pass | - | - | pass | as expected |
| M31 | `T \| null`: `??`, compare, print, nested `(T \| null) \| null` | as described | SPEC Null | yes | [nullable](../crates/amy_cli/tests/cases/nullable.amy), [whole_compare](../crates/amy_cli/tests/cases/whole_compare.amy) | pass | pass | pass | pass | as expected |
| M32 | `T \| null` used without a check | rejected | SPEC Null | yes | [fail_nullable_unchecked](../crates/amy_cli/tests/cases/fail_nullable_unchecked.amy), [fail_nullable_arithmetic](../crates/amy_cli/tests/cases/fail_nullable_arithmetic.amy) | pass | - | - | pass | as expected |
| M33 | `?.`, `!` after a value | do not exist | #23 | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | `?.` is #23; #51 |
| M34 | classes, `interface` with fields, `readonly`, `Set` | do not exist; clear message | SPEC Not implemented | left out on purpose | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51 |

### Output

| | Feature | Expected | Source | In Amy | Tests | `-O3` | Sanitized | `amy test` | Result | Observed, issue |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| O1 | `print` text, empty text, Unicode, line breaks inside | exact bytes and one `\n` | SPEC Printing | yes | [print_template](../crates/amy_cli/tests/cases/print_template.amy), [strings](../crates/amy_cli/tests/cases/strings.amy) | pass | pass | pass | pass | as expected |
| O2 | `print` numbers: limits, floats, `-0`, NaN, infinity, exponents | shortest text that reads back | SPEC Printing | yes | [whole_numbers](../crates/amy_cli/tests/cases/whole_numbers.amy), [floats](../crates/amy_cli/tests/cases/floats.amy), [floats.rs](../crates/amy_cli/tests/floats.rs) | pass | pass | pass | pass | as expected |
| O3 | `print` `bool`, `null`, enum, tuple, array, nested array, map | as described | SPEC Printing | yes | [print_nested](../crates/amy_cli/tests/cases/print_nested.amy), [tuples](../crates/amy_cli/tests/cases/tuples.amy), [maps](../crates/amy_cli/tests/cases/maps.amy) | pass | pass | pass | pass | as expected |
| O4 | interpolation of every type, nested templates, calls that print | values first, then the text | SPEC Strings | yes | [print_template](../crates/amy_cli/tests/cases/print_template.amy), [print_nested](../crates/amy_cli/tests/cases/print_nested.amy) | pass | pass | pass | pass | as expected |
| O5 | `print` without or with several arguments | rejected, clear message | skill "What to write instead" | yes | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | one value; put several into a template |
| O6 | `print` of a function, struct without `format`, `void` | rejected at the call | SPEC Printing | yes | [fail_print_items](../crates/amy_cli/tests/cases/fail_print_items.amy), [fail_void_value](../crates/amy_cli/tests/cases/fail_void_value.amy) | pass | - | - | pass | as expected |
| O7 | `printError` goes to standard error, unbuffered | nothing on standard output | SPEC Printing | yes | [print.rs](../crates/amy_cli/tests/print.rs) | pass | - | - | pass | as expected |
| O8 | order of `print` and `printError` into one pipe | order of the calls is not promised; `print` first at the end | SPEC Printing | yes | [print.rs](../crates/amy_cli/tests/print.rs) | pass | - | - | pass | as expected |
| O9 | exit status 0, 1 (error), 101 (panic), `quit(n)` | as described | SPEC Errors, Panics | yes | [failures.rs](../crates/amy_cli/tests/failures.rs), [cleanup.rs](../crates/amy_cli/tests/cleanup.rs) | pass | - | - | pass | as expected |
| O10 | output lost (disk full, closed pipe) | message, exit 101 | SPEC Printing | yes | [print.rs](../crates/amy_cli/tests/print.rs) | pass | - | - | pass | as expected |
| O11 | everything printed before a panic, `quit` or error is written | in full | SPEC Panics | yes | [panic_message](../crates/amy_cli/tests/cases/panic_message.amy), [error_uncaught](../crates/amy_cli/tests/cases/error_uncaught.amy), [print.rs](../crates/amy_cli/tests/print.rs) | pass | pass | pass | pass | as expected |
| O12 | `"log"`: `info`, `warn`, `error`, `debug`, `inspect` | standard error; `debug` only with `AMY_DEBUG` | SPEC Standard library | yes | [log.rs](../crates/amy_cli/tests/log.rs) | pass | - | - | fixed | Was: `inspect` showed `[1, "x"]` as `Tuple { 0: 1, 1: "x" }`. Shows the tuple now |
| O13 | `console.log` | does not exist, hint at `print` | skill "What to write instead" | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51 |

### Errors and memory

| | Feature | Expected | Source | In Amy | Tests | `-O3` | Sanitized | `amy test` | Result | Observed, issue |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| E1 | `throw`, `try` block, `catch (e)`, `catch` without a name | handler runs | SPEC Errors | yes | [errors](../crates/amy_cli/tests/cases/errors.amy) | pass | pass | pass | pass | as expected |
| E2 | `try x catch y` | `y` only runs on an error | SPEC Errors | yes | [errors](../crates/amy_cli/tests/cases/errors.amy) | pass | pass | pass | pass | as expected |
| E3 | `e.message`, `e.code`, printing an error | as given; code may be empty | SPEC Errors | yes | [errors](../crates/amy_cli/tests/cases/errors.amy), [fs](../crates/amy_cli/tests/cases/fs.amy) | pass | pass | pass | pass | as expected |
| E4 | throwing something else than an `Error` | rejected | SPEC Errors | yes | [fail_error_type](../crates/amy_cli/tests/cases/fail_error_type.amy) | pass | - | - | pass | as expected |
| E5 | calling what can fail without `try` | rejected | SPEC Errors | yes | [fail_error_unmarked](../crates/amy_cli/tests/cases/fail_error_unmarked.amy) | pass | - | - | pass | as expected |
| E6 | `try` where nothing can fail | rejected | SPEC Errors | yes | [fail_error_needless](../crates/amy_cli/tests/cases/fail_error_needless.amy), [fail_throws_needless_try](../crates/amy_cli/tests/cases/fail_throws_needless_try.amy) | pass | - | - | pass | as expected |
| E7 | exported function without `throws` | rejected | SPEC Errors | yes | [fail_error_export](../crates/amy_cli/tests/cases/fail_error_export.amy) | pass | - | - | pass | as expected |
| E8 | throw again from `catch`, nested `try` | outer handler gets it | SPEC Errors | yes | [errors](../crates/amy_cli/tests/cases/errors.amy), [failures.rs](../crates/amy_cli/tests/failures.rs) | pass | pass | pass | pass | as expected |
| E9 | `throws E` through a function argument | fails only if the argument does | SPEC Errors | yes | [throws_passed_on](../crates/amy_cli/tests/cases/throws_passed_on.amy) | pass | pass | pass | pass | as expected |
| E10 | uncaught error | report with place and calls, exit 1 | SPEC Reports | yes | [error_uncaught](../crates/amy_cli/tests/cases/error_uncaught.amy), [failures.rs](../crates/amy_cli/tests/failures.rs) | pass | pass | pass | pass | as expected |
| E11 | `finally` | does not exist | SPEC Not implemented | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | `atEnd` of `"cleanup"` does it; #51 |
| E12 | `panic` | message, place, exit 101, no `drop` | SPEC Panics | yes | [panic_message](../crates/amy_cli/tests/cases/panic_message.amy), [failures.rs](../crates/amy_cli/tests/failures.rs) | pass | pass | pass | pass | as expected |
| E13 | `atEnd`, `run`, `disarm` | once, newest first, also on panic and `quit` | SPEC Panics | yes | [cleanup](../crates/amy_cli/tests/cases/cleanup.amy), [cleanup.rs](../crates/amy_cli/tests/cleanup.rs) | pass | pass | pass | pass | as expected |
| E14 | `drop` on scope end, reassign, `break`, `continue`, `return`, `throw` | exactly once | SPEC Ownership | yes | [ownership](../crates/amy_cli/tests/cases/ownership.amy), [errors](../crates/amy_cli/tests/cases/errors.amy), [partial_moves](../crates/amy_cli/tests/cases/partial_moves.amy) | pass | pass | pass | pass | as expected |
| E15 | use after move, maybe moved, moved in a loop | rejected, names the move | SPEC Ownership | yes | [fail_own_use_after_move](../crates/amy_cli/tests/cases/fail_own_use_after_move.amy), [fail_own_maybe_moved](../crates/amy_cli/tests/cases/fail_own_maybe_moved.amy), [fail_own_move_twice_in_loop](../crates/amy_cli/tests/cases/fail_own_move_twice_in_loop.amy) | pass | - | - | pass | as expected |
| E16 | moving a field out | rest stays usable, freed once | SPEC Ownership | yes | [partial_moves](../crates/amy_cli/tests/cases/partial_moves.amy), [move_field](../crates/amy_cli/tests/cases/move_field.amy) | pass | pass | pass | pass | as expected |
| E17 | borrow outlives or conflicts with a change | rejected | SPEC Ownership | yes | [borrows](../crates/amy_cli/tests/cases/borrows.amy), [fail_borrow_then_push](../crates/amy_cli/tests/cases/fail_borrow_then_push.amy), [fail_borrow_return_local](../crates/amy_cli/tests/cases/fail_borrow_return_local.amy) | pass | pass | pass | pass | as expected |
| E18 | aliasing: two `mut` to one value | rejected | SPEC Ownership | yes | [fail_own_mut_twice](../crates/amy_cli/tests/cases/fail_own_mut_twice.amy), [fail_own_mut_field_overlap](../crates/amy_cli/tests/cases/fail_own_mut_field_overlap.amy) | pass | - | - | pass | as expected |
| E19 | array, slice and text bounds at -O3 | panic, never outside memory | SPEC Panics | yes | [panic_count_past_end](../crates/amy_cli/tests/cases/panic_count_past_end.amy), [panic_slice](../crates/amy_cli/tests/cases/panic_slice.amy) | pass | pass | pass | pass | as expected |
| E20 | out of memory, too large arrays | panic | SPEC Panics | yes | [generated.rs](../crates/amy_cli/tests/generated.rs) | pass | - | - | pass | as expected |
| E21 | `unsafe` needed for `Ptr` and C | rejected without | SPEC Unsafe code | yes | [fail_pointer_unsafe](../crates/amy_cli/tests/cases/fail_pointer_unsafe.amy), [fail_extern](../crates/amy_cli/tests/cases/fail_extern.amy) | pass | - | - | pass | as expected |
| E22 | C interop: structs, callbacks, variadic, libraries | as described | SPEC Unsafe code | yes | [foreign](../crates/amy_cli/tests/cases/foreign.amy), [extern_structs](../crates/amy_cli/tests/cases/extern_structs.amy), [foreign.rs](../crates/amy_cli/tests/foreign.rs), [structs.rs](../crates/amy_cli/tests/structs.rs) | pass | pass | pass | pass | as expected |
| E23 | sanitizer finds use after free, double free, leak, overflow | reports each | SPEC Unsafe code | yes | [sanitize_use_after_free](../crates/amy_cli/tests/cases/sanitize_use_after_free.amy), [sanitize_double_free](../crates/amy_cli/tests/cases/sanitize_double_free.amy), [sanitize_leak](../crates/amy_cli/tests/cases/sanitize_leak.amy), [sanitize_overflow](../crates/amy_cli/tests/cases/sanitize_overflow.amy) | - | pass | - | pass | needs clang's sanitizer; checked at `-O0` |
| E24 | random programs neither leak nor touch freed memory | none does | internal | yes | [ownership_fuzz.rs](../crates/amy_cli/tests/ownership_fuzz.rs) | pass | - | - | pass | bounded in the suite; longer runs only on a server |

### Modules and runtime

| | Feature | Expected | Source | In Amy | Tests | `-O3` | Sanitized | `amy test` | Result | Observed, issue |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| R1 | import and export of functions, structs, enums, constants, types, interfaces | works across files | SPEC Programs | yes | [enums](../crates/amy_cli/tests/cases/enums.amy), [export_from](../crates/amy_cli/tests/cases/export_from.amy), [defaults](../crates/amy_cli/tests/cases/defaults.amy) | pass | pass | pass | pass | as expected |
| R2 | `export { a } from` | passes the name on | SPEC Programs | yes | [export_from](../crates/amy_cli/tests/cases/export_from.amy), [fail_export_from](../crates/amy_cli/tests/cases/fail_export_from.amy) | pass | pass | pass | pass | as expected |
| R3 | missing file, missing name, private name | rejected at the import | SPEC Programs | yes | [fail_import_missing](../crates/amy_cli/tests/cases/fail_import_missing.amy), [fail_import_private](../crates/amy_cli/tests/cases/fail_import_private.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | as expected |
| R4 | imports in a circle | rejected | SPEC Programs | yes | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | as expected |
| R5 | imported file with statements | rejected | SPEC Programs | yes | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | fixed | Was: said first that the file has no such constant. Now only the reason |
| R6 | import twice, unused import, two names that clash | first two allowed; clash rejected | not documented | yes | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | pass | as expected |
| R7 | relative paths: `./`, `../`, folders | next to the importing file | SPEC Programs | yes | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | fixed | Was: a byte order mark at the start was a mistake. Skipped now |
| R8 | default export, `import * as`, `import x`, `require` (`import { a as b }` exists since #65, L12) | do not exist; clear message | skill "What to write instead" | missing | [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | - | - | message unclear | #51 |
| R9 | initialization order | top level from top to bottom; constants at compile time | SPEC Programs | yes | [constant_functions](../crates/amy_cli/tests/cases/constant_functions.amy), [constants.rs](../crates/amy_cli/tests/constants.rs) | pass | pass | pass | pass | as expected |
| R10 | `amy -e`, arguments, standard input | same as a file | CLI help | yes | [eval.rs](../crates/amy_cli/tests/eval.rs) | pass | - | - | pass | as expected |
| R11 | tasks: `run`, `thread`, `task`, `join`, `cancel`, `limit` | as described | SPEC Threads | yes | [group](../crates/amy_cli/tests/cases/group.amy), [group_limit](../crates/amy_cli/tests/cases/group_limit.amy), [threads.rs](../crates/amy_cli/tests/threads.rs) | pass | pass | pass | pass | as expected |
| R12 | data races | do not compile | SPEC Threads | yes | [fail_parallel_change](../crates/amy_cli/tests/cases/fail_parallel_change.amy), [fail_group_two_tasks](../crates/amy_cli/tests/cases/fail_group_two_tasks.amy), [fail_task_changes_local](../crates/amy_cli/tests/cases/fail_task_changes_local.amy) | pass | - | - | pass | as expected |
| R13 | channels: order, room 0, closing, `null` as value | as described | SPEC Channels | yes | [channels](../crates/amy_cli/tests/cases/channels.amy), [channel_events](../crates/amy_cli/tests/cases/channel_events.amy), [threads.rs](../crates/amy_cli/tests/threads.rs) | pass | pass | pass | pass | as expected |
| R14 | `Mutex`, `Atomic` | as described | SPEC Shared values | yes | [mutex](../crates/amy_cli/tests/cases/mutex.amy), [atomic](../crates/amy_cli/tests/cases/atomic.amy), [panic_mutex_twice](../crates/amy_cli/tests/cases/panic_mutex_twice.amy) | pass | pass | pass | pass | as expected |
| R15 | `restart`, `checkCancelled`, `sleep` | as described | SPEC Starting again | yes | [restart](../crates/amy_cli/tests/cases/restart.amy), [clock](../crates/amy_cli/tests/cases/clock.amy) | pass | pass | pass | pass | as expected |
| R16 | `"net"`, `"http"` | as described | SPEC Connections, Windows | yes | [http.rs](../crates/amy_cli/tests/http.rs), [threads.rs](../crates/amy_cli/tests/threads.rs) | pass | - | - | pass | as expected |
| R17 | `"fs"`: files, folders, pieces, errors | as described; codes of C | SPEC Standard library | yes | [fs](../crates/amy_cli/tests/cases/fs.amy), [fs_folder](../crates/amy_cli/tests/cases/fs_folder.amy) | pass | pass | pass | pass | as expected |
| R18 | `"process"`: `args`, `quit` | as described | SPEC Standard library | yes | [eval.rs](../crates/amy_cli/tests/eval.rs), [cleanup.rs](../crates/amy_cli/tests/cleanup.rs) | pass | - | - | pass | as expected |
| R19 | `JSON.parse`, `JSON.stringify` | as described | SPEC Standard library | yes | [json](../crates/amy_cli/tests/cases/json.amy), [json_errors](../crates/amy_cli/tests/cases/json_errors.amy), [json_spaces](../crates/amy_cli/tests/cases/json_spaces.amy), [json_drop](../crates/amy_cli/tests/cases/json_drop.amy) | pass | pass | pass | pass | as expected |
| R20 | `JSON` with enums and unions | writing enums only | SPEC Standard library | missing | [fail_json_type](../crates/amy_cli/tests/cases/fail_json_type.amy) | pass | - | - | pass | as expected |
| R21 | `"math"` | results of C; exact ones exact | SPEC Math | yes | [math](../crates/amy_cli/tests/cases/math.amy), [math_reference](../crates/amy_cli/tests/cases/math_reference.amy) | pass | pass | pass | pass | as expected |
| R22 | `"clock"` | only goes forward; waits at least so long | SPEC Time | yes | [clock](../crates/amy_cli/tests/cases/clock.amy) | pass | pass | pass | pass | as expected |
| R23 | `"terminal"` | as described | SPEC Terminal | yes | [terminal.rs](../crates/amy_cli/tests/terminal.rs) | pass | - | - | pass | as expected |
| R24 | `"audio"` | as described; needs a device for `open` | SPEC Sound | yes | [audio](../crates/amy_cli/tests/cases/audio.amy), [audio.rs](../crates/amy_cli/tests/audio.rs) | pass | pass | pass | pass | tests end early without a sound device |
| R25 | `"ui"` | as described; needs a graphics processor | SPEC Windows | yes | [ui.rs](../crates/amy_cli/tests/ui.rs), [ui_theme_fields](../crates/amy_cli/tests/cases/ui_theme_fields.amy) | pass | pass | pass | pass | tests end early without a graphics processor |
| R26 | `"test"`, `amy test`, `t.within` | as described | SPEC Tests | yes | [test.rs](../crates/amy_cli/tests/test.rs) | pass | - | - | pass | as expected |
| R27 | `"bench"`, `amy bench` | as described | SPEC Tests | yes | [test.rs](../crates/amy_cli/tests/test.rs) | pass | - | - | pass | as expected |
| R28 | `"system"`: `systemError` | code is C's name | SPEC Standard library | yes | [fs](../crates/amy_cli/tests/cases/fs.amy) | pass | pass | pass | pass | as expected |

### Features together

| | Feature | Expected | Source | In Amy | Tests | `-O3` | Sanitized | `amy test` | Result | Observed, issue |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| X1 | filter by a captured condition, `indexOf`, branch on `null`, print | exact output | issue #41 | yes | [audit_together](../crates/amy_cli/tests/cases/audit_together.amy) | pass | pass | pass | pass | as expected |
| X2 | the same in a function that returns early | nothing left behind | issue #41 | yes | [audit_together](../crates/amy_cli/tests/cases/audit_together.amy) | pass | pass | pass | pass | as expected |
| X3 | the same in a function that throws | caught outside, freed once | issue #41 | yes | [audit_together](../crates/amy_cli/tests/cases/audit_together.amy) | pass | pass | pass | pass | as expected |
| X4 | map of arrays, grouped, sorted, destructured, printed | exact output | issue #41 | yes | [audit_together](../crates/amy_cli/tests/cases/audit_together.amy) | pass | pass | pass | pass | as expected |
| X5 | union in a map in a loop with `switch`, `continue`, early `return` | exact output | issue #41 | yes | [audit_together](../crates/amy_cli/tests/cases/audit_together.amy) | pass | pass | pass | pass | as expected |
| X6 | generic function with an interface limit, given an arrow that throws | error reaches the caller | issue #41 | yes | [audit_together](../crates/amy_cli/tests/cases/audit_together.amy) | pass | pass | pass | pass | as expected |
| X7 | random search, filter, slice, split, replace against Rust | same results, seed kept | issue #41 | yes | [text_search](../crates/amy_cli/tests/cases/text_search.amy), [sort_random](../crates/amy_cli/tests/cases/sort_random.amy), [maps_random](../crates/amy_cli/tests/cases/maps_random.amy), [audit.rs](../crates/amy_cli/tests/audit.rs) | pass | pass | pass | pass | as expected |

## Defects, worst first

All of these are fixed, each with a test that fails without the fix.

| | What happened | Row |
| --- | --- | --- |
| 1 | The compiler crashed: `struct A { a: A }` as the key of a map or in a fixed array | M13 |
| 2 | `let a` was left out of the program, without a word, if a constant or an import was called `a` | V39 |
| 3 | `xs.sort((a, b) => a - b)` on unsigned numbers did not sort: the difference is never below 0 | A28 |
| 4 | Two `extend` with a method of the same name: the first one ran, even in a file that had the other | F30 |
| 5 | Fields, methods, members, parameters and variables of one block could be there twice; so could a `case` | V39, S14, F36, M10, M20 |
| 6 | `extend` on an enum had no effect | F28 |
| 7 | `"abc".indexOf("a", 4)` was a panic, `[1].indexOf(1, 4)` was not | T18 |
| 8 | `-x` of a constant with the smallest number did not compile | V13 |
| 9 | A file that starts with a byte order mark did not compile | R7 |
| 10 | `inspect` showed the inside of tuples; importing a file that runs statements gave a second, wrong message | O12, R5 |

**This rejects programs that compiled before:** a name that is declared twice in one block. Rename one of them, or give it a block of its own.

Open:

| | What | Kind |
| --- | --- | --- |
| [#51](https://github.com/gkio/amy-lang/issues/51) | Messages about JavaScript that Amy does not have name a token, not the way out | unclear message |
| [#52](https://github.com/gkio/amy-lang/issues/52) | `includes` on numbers takes 3.1 times as long as in Rust, `indexOf` twice as long as in Bun | speed |

## Speed

Apple M1 Max, whole programs, medians of 10 runs. `amy profile run` on a program with all the usual work puts `indexOf` on numbers first.

| | Amy | Rust | Bun |
| --- | --- | --- | --- |
| `filter`, 2,000 times 100,000 numbers | 101 ms, 4.4 MB | 157 ms, 4.6 MB | 343 ms, 56.5 MB |
| `indexOf`, 20,000 times 20,000 numbers | 68.3 ms, 1.9 MB | 67.6 ms, 2.0 MB | 34.7 ms, 14.5 MB |
| `includes`, the same | 68.0 ms | 21.8 ms | 42.3 ms |

`filter` starts empty and grows: 13.7 reallocations for each call. Asking for all the room at once would need more memory whenever little passes.

## What is missing, most useful first

This is an order, not a plan: a feature is built when a program needs it. [#27](https://github.com/gkio/amy-lang/issues/27) has the reasons for most of what is left out. "Today" compiles; "wanted" does not.

**1. A new value after `??` when the left side is borrowed** (C6). Looking up a list that may not be there is the most common use of a map of lists.

```ts
const group = groups.get(name) ?? []                                 // wanted
const group = groups.get(name); const n = group == null ? 0 : group.length   // today
```

**2. `?.`** (M33, [#23](https://github.com/gkio/amy-lang/issues/23))

```ts
print(user.city?.length ?? 0)                                        // wanted
const city = user.city; print(city == null ? 0 : city.length)        // today
```

**3. `clone` of a whole array.**

```ts
const other = xs.clone()                                             // wanted
const other = xs.map(x => x)                                         // today, and only for text and plain data
```

**4. `Set<T>`** (M34, planned in #27)

```ts
const seen = new Set<i64>(); seen.add(x)                             // wanted
const seen = new Map<i64, bool>(); seen.set(x, true)                 // today
```

**5. `break` in `for..in`** (C18). Labels are there since #168.

```ts
for (const key in point) if (point[key] == 0) break                  // wanted
all: for (const p of [0]) for (const key in point) if (point[key] == 0) break all   // today
```

**6. A function inside a function that calls itself** (F13, F16)

```ts
function visit(root: Node) { let n = 0; const go = (node: Node) => { n++; for (const c of node.children) go(c) }; go(root) }   // wanted
function go(node: Node, mut n: i64) { … }                            // today, at the top level
```

**7. Other names for imports** (R8), once two files export the same name.

```ts
import { parse as parseDate } from "./date"                          // wanted
```

**8. Reading enums and unions from JSON** (R20)

```ts
const shape: Shape = JSON.parse(text)                                // wanted
```

Not proposed: `finally` (`atEnd` of `"cleanup"` also runs after a panic), `class`, `var`, overloads, conditional types, `**`, `>>>`, `typeof`, enum members with values, and `switch` as a value. Amy has another way for each, and #51 will name it.
