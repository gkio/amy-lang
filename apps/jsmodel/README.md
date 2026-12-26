# What names mean

Says for every name in a file of JavaScript or TypeScript which declaration it belongs to, in which scope, whether it is read or written, and whether it is a value or a type.
For linters, bundlers and everything else that changes or judges programs. It reads the tree of [`jsparse`](../jsparse/README.md).

```ts
import { modelOf } from "../jsmodel/model"
import { parse } from "../jsparse/parse"
import { Goal, Language } from "../jsparse/scan"

const tree = parse("type A = 1; const A = 2; export { A }", Language.TypeScript, Goal.Module)
if (tree.problem == null) {
  const model = modelOf(tree)
  for (let i = 0; i < model.symbols.length; i++) print(`${model.nameOf(i)}: ${model.declarationsOf(i).length} declarations, ${model.usesIn(i).length} uses`)
  print(model.free().join())      // names that nobody declares
}
```

| | |
| --- | --- |
| `model.scopes` | node, the scope around it, kind, and whether it is `STRICT` or `UNCERTAIN` (`eval` or `with` can change what a name means). The first is the file |
| `model.symbols`, `symbolsIn(scope)` | name, scope, and how it is declared: `VAR`, `LET`, `IMPORT`, `TYPE`... One can be several, such as an `interface` and a `function` |
| `declarationsOf(symbol)`, `usesIn(symbol)` | nodes, and numbers of references, in the order of the text |
| `model.references`, `at(node)` | node, symbol or -1, scope, `READ`, `WRITE`, `INITIAL` (`const a = 1`), `AS_VALUE`, `AS_TYPE`, `AS_SPACE` (`A` in the type `A.B`) |
| `find(scope, name)` | what a name would mean there, for tools that add code |
| `free(types)` | names without a declaration, each once |
| `parentsOf(tree)` | the node around each node. Only for those who ask |
| `globalsOf(["es2024", "browser"])` | names that are there anyway, and whether they may get another value (`globals.amy`). The lists come from the npm package [`globals`](../../LICENSES/globals.txt), `globals.py` gets new ones |

| `mistakes(tree, model, file, isTypeScript)` | what no engine runs, but only shows when the names are known (`mistakes.amy`), as [problems](../problems/README.md) with both places |

Nothing here calls itself, so a file nested as deep as `jsparse` allows does not end the program. `\u0061` and `a` are one name.

**A function in a block of an old script** can be seen outside of the block too. It has two symbols then, and `twin` of the inner one is the outer one, which has no declaration of its own.
Who gives them new names has to give both the same.

## Mistakes

`mistakes` finds a name that is declared twice, also by a `var` that goes out through a block with such a `let`, and `export { a }` without an `a`:

```
error declared-twice: `a` is declared twice
```

`check` of `jsparse` finds what needs no names. Both together refuse all 4,802 wrong programs of Test262 and accept all 47,812 right ones. Of 24,437 files of VS Code, Vite, Astro and
packages of npm, they report names in three, all test files that are wrong on purpose.

In TypeScript, what goes together is allowed: overloads, `interface` twice or with a `class`, `enum` and `namespace`, a type and a value. What depends on types in other files is left to a type
checker: an `import` with the name of something in the file, for example. A function twice at the top of a script is fine in JavaScript.

## What can run

`flow.amy` says for a function, a program, the value of a field or a static block what can run after what. Only what somebody asks about is built.

```ts
import { Flow, codeIn } from "../jsmodel/flow"

let flow = Flow.of(tree)
for (const code of codeIn(tree)) {        // all functions and so on
  flow.build(tree, code)
  if (flow.fallsOut()) { ... }            // the end is reached without a `return`
  flow.reaches(node, tree)                // whether a node in it can run
  flow.passes(tree, from, [a, b])         // whether every way from a node to a normal end passes one of these
}
```

`flow.segments` has the segments, the ways between them (`after`, `before`, with those that go back in a loop marked), and those that end with `return` or `throw`. `flow.marks` says from which
place on the code belongs to which segments.

**They are ESLint's code paths:** the same segments with the same numbers, so rules in JavaScript can get the events they know. All 247 tests of ESLint for them (at commit 1f911d79) give the
same ways (`benchmarks/jsmodel/flow.py`). So did 3,590 of 3,591 files of VS Code, Vite, Astro and packages of npm with 66,407 pieces of code, compared once with what ESLint itself finds there. In the last one, ESLint takes the
name of a type in a `try` for something that can fail. The rules for this come from its [`code-path-state.js`](../../LICENSES/eslint.txt).

- After `try { return 1 } finally { log() }`, nothing can run. `finally` has two segments for each place: after a normal end, and on the way out.
- Only a literal is a constant condition: `while (true)` does not end without a `break`, `while (DEBUG)` can.
- `await` is no branch, as in ESLint. The first thing in a `try` that can fail is where the way to `catch` begins, not each of them.
- A way has no kind but going back. Whether it is a jump or an exception shows in where it leads.

## Checked against `@typescript-eslint/scope-manager`

`benchmarks/jsmodel/compare.cjs` compares scopes, symbols, declarations, references and names without a declaration.

| | files | |
| --- | ---: | --- |
| Its own 297 small programs | 297 | all the same |
| VS Code, `src` | 11,968 | all the same but one, which has a `namespace A.B`: 4.9 million references |
| TypeScript's tests (`tests/cases`) | 13,334 | 11,494 the same, 139 with a reason from the list below, 43 looked at one by one. In the other 1,658, one of the two parsers finds a mistake |

What is not the same, on purpose:

- **No scope for what declares nothing:** a block without `let`, a `for` without one, a `catch` without a name, `switch` without a `case`, `static { }`, and `constructor();` without a body.
- **A class is one symbol,** not a second one inside of itself, and a `var` with the name of a parameter is that parameter.
- **`function f(a = x) { var x }`:** no scope for the parameters. What stands in front of the body does not see what the body declares.
- **One reference for each name:** theirs has two for `a` in `[a = 1] = b`.
- **A function in a block of an old script** can be seen outside, as the language says. Theirs cannot.
- **`if (a) function f() { }`** gives the function a block of its own, as the language says, and so does a label in a block.
- **`namespace A.B { }`** declares `A`. For theirs it declares nothing.
- **`export as namespace X`** is no use of `X`, and `<a:b>` in JSX none of `a`. `<this.x>` uses no variable.
- **`arguments`** has no symbol, but the flag `ARGUMENTS`. If a parameter has this name, it is that parameter.

What theirs leaves out and we have, in the 43: `[key]` in an `enum`, types in `catch (e: any)`, defaults of parameters in signatures, decorators of constructors and of methods without a body,
writes through `(a satisfies T) = 1`, and names that are only the same without their escapes.

## Speed

`typescript.js`, 9.1 MB: 944,939 nodes, 28,999 scopes, 65,818 symbols, 268,637 references. Best of 20, three times over in turns, one thread, M1 Max.

| | Amy | Oxc 0.164.0 | scope-manager 8 |
| --- | ---: | ---: | ---: |
| Parser | **15.1 ms** | 24.6 to 24.9 | |
| Model | **21.0 to 21.3 ms** | 22.3 to 22.4, with the mistakes | 299 |
| Mistakes | **0.36 ms** | | |
| Ways through all 21,689 functions, 157,539 segments | 16.3 to 16.7 ms | **8.3 to 8.5**, on top of its model | |
| Memory of the program at most, with the text and the tree | **50 MB**, 22 without the model | 84 MB | |

Oxc also looks in this pass for some of what `check` finds here (8.2 ms), and links each node with the one around it, so the two do not do exactly the same work.

Who does not ask for ways pays nothing for them. Oxc makes a simpler graph, without copies for `finally` and not that of ESLint, in the same pass as its model, and always for the whole file.
The ways need 8.4 MB more here, nearly all of it 8 bytes for each node.

AmyBuild still has scopes of its own in `names.amy` and `scope.amy`.
