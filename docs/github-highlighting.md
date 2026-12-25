# Amy on GitHub

GitHub does not know Amy. Until it does, [`.gitattributes`](../.gitattributes) tells it to treat `.amy` files as JavaScript:

```
*.amy linguist-language=JavaScript
```

**What that brings.** Files have colours. Text, comments, numbers and the words that both languages share are right. What only
Amy has, such as `struct`, `mut`, `throws` and `i64`, is not known to the JavaScript grammar.

**What it costs.** GitHub also *counts* them as JavaScript, so the language bar of this repository shows JavaScript that is not
there. With `linguist-detectable=false` behind it, Amy would be missing from the bar instead of having the wrong name.

**What it does not do.** It only counts in this repository; others need the line too. And GitHub never reads our own grammar,
[`amy.tmLanguage.json`](../editors/vscode/amy.tmLanguage.json): what is improved there shows up in VS Code only.

**When to delete it.** Once a `.amy` file in a repository *without* this line is shown as Amy. A merged pull request is not
enough, since GitHub.com only changes with the next release of Linguist. Then delete the line and its comment, but keep the one
with `-text`, which has nothing to do with this.

## The grammar

There is one, `source.amy`, for VS Code now and for GitHub later. `editors/vscode/test/grammar` reads it with the packages that VS Code
uses, and goes through all programs in `std/`, `examples/` and `apps/`:

```sh
cd editors/vscode/test/grammar && npm install && npm test
```

## The way to real support

GitHub takes its languages from [Linguist](https://github.com/github-linguist/linguist). Nothing has been sent there. The rules
are those of December 2026; read [CONTRIBUTING.md](https://github.com/github-linguist/linguist/blob/main/CONTRIBUTING.md) again before.

1. **Is Amy used enough?** This comes first, and most likely it is not yet. Linguist wants at least 2,000 `.amy` files that GitHub's search
   has indexed in the last year, without forks, and spread over many users and repositories. Files of one owner do not
   prove that. Count with [`path:*.amy NOT is:fork`](https://github.com/search?q=path%3A*.amy+NOT+is%3Afork&type=code); that is still to be done.
2. **Is `.amy` free?** Look for it in [`languages.yml`](https://github.com/github-linguist/linguist/blob/main/lib/linguist/languages.yml), and in
   the search for files that are something else: weather data has the ending too. If another language has it, both need samples.
3. **Add the language**, without `language_id`, which `script/update-ids` makes. The colour is a proposal: the pink of our charts.

   ```yaml
   Amy:
     type: programming
     color: "#d6336c"
     extensions:
     - ".amy"
     tm_scope: source.amy
     ace_mode: text
   ```

4. **Add the grammar** with `script/add-grammar <repository>`. Its licence has to be an accepted one; ours is MIT. Two things to settle:
   - Linguist [looks for `.json` grammars only in folders called `grammars` or `syntaxes`](https://github.com/github-linguist/linguist/discussions/7605).
     Either ours moves to `editors/vscode/syntaxes/`, or a small repository gets a copy that is made from it, never edited there.
   - Its expressions have to work in PCRE as well as in Oniguruma, which VS Code uses. Linguist's compiler checks that; ours have
     not been through it.
5. **Add samples** to `samples/Amy/`: real programs with their licence, no "hello world". For example
   [`wc.amy`](../examples/wc.amy), [`tree.amy`](../examples/tree.amy) and [`document.amy`](../examples/edit/document.amy).
6. **Open the pull request** with their template filled in and a link to the search from step 1. Without these it is not read.

Sources: [overrides](https://github.com/github-linguist/linguist/blob/main/docs/overrides.md), and
[since when they change the colours](https://github.com/github-linguist/linguist/pull/3518).
