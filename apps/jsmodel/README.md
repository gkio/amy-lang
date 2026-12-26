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

Nothing here calls itself, so a file nested as deep as `jsparse` allows does not end the program. `\u0061` and `a` are one name.

**A function in a block of an old script** can be seen outside of the block too. It has two symbols then, and `twin` of the inner one is the outer one, which has no declaration of its own.
Who gives them new names has to give both the same.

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
| Model | **20.4 to 20.6 ms** | 22.3 to 22.4 | 299 |
| Memory of the program at most, with the text and the tree | **50 MB**, 22 without the model | 84 MB | |

Oxc looks for mistakes in the same pass and links each node with the one around it, so the two do not do exactly the same work.

Not here yet: mistakes such as two `let` of one name (#293), and the way that a program takes (#284). AmyBuild still has scopes of its own in `names.amy` and `scope.amy`.
