package main

import (
	"fmt"
	"math/rand"
	"os"
	"path/filepath"
	"strings"
)

// One seeded description. Every language gets the same modules, functions, calls and imports from it.
type module struct {
	functions []function
	imports   []int // modules with lower numbers, in order
}

type function struct {
	factor, offset int
	calls          [2]int // a function of another module: its module and number; module -1 if there is none
}

const functionsPerModule = 8

func describe(files int, seed int64) []module {
	random := rand.New(rand.NewSource(seed))
	modules := make([]module, files)
	for i := range modules {
		used := map[int]bool{}
		for f := 0; f < functionsPerModule; f++ {
			fn := function{factor: 2 + random.Intn(90), offset: random.Intn(1000), calls: [2]int{-1, 0}}
			if i > 0 && f%2 == 0 {
				// Every module uses the one before it, so that opening the last file needs all of them.
				to := i - 1
				if f > 0 {
					to = random.Intn(i)
				}
				fn.calls = [2]int{to, random.Intn(functionsPerModule)}
				used[to] = true
			}
			modules[i].functions = append(modules[i].functions, fn)
		}
		for m := 0; m < i; m++ {
			if used[m] {
				modules[i].imports = append(modules[i].imports, m)
			}
		}
	}
	return modules
}

// What differs between the languages: how things are written, and what a right answer looks like.
type language struct {
	id, extension     string
	mismatch          string // the error for a text where a whole number is needed
	hover             string // the signature of `twice`
	write             func(folder string, modules []module) string
	callLine, prefix  string // the line with the call that is edited, and what is before the argument
	typed, typedEnd   string // a statement typed key by key that ends in a mismatch
	prefixDeclaration string // what is directly before the name in the declaration of `twice`
}

func name(m, f int) string { return fmt.Sprintf("scale%d_%d", m, f) }

func save(path, text string) {
	must(os.MkdirAll(filepath.Dir(path), 0o755))
	must(os.WriteFile(path, []byte(text), 0o644))
}

// `body` renders one function, `head` the imports of a module: for each imported module, the functions used.
func render(modules []module, i int, head func(m int, names []string) string, body func(m, f int, fn function) string) string {
	var out strings.Builder
	for _, m := range modules[i].imports {
		seen, names := map[int]bool{}, []string{}
		for _, fn := range modules[i].functions {
			if fn.calls[0] == m && !seen[fn.calls[1]] {
				seen[fn.calls[1]] = true
				names = append(names, name(m, fn.calls[1]))
			}
		}
		out.WriteString(head(m, names))
	}
	for f, fn := range modules[i].functions {
		out.WriteString(body(i, f, fn))
	}
	return out.String()
}

func languages() map[string]language {
	list := func(names []string) string { return strings.Join(names, ", ") }

	script := func(extension, number, void string) func(string, []module) string {
		return func(folder string, modules []module) string {
			head := func(m int, names []string) string {
				return fmt.Sprintf("import { %s } from \"./m%d\"\n", list(names), m)
			}
			body := func(m, f int, fn function) string {
				inner := "sum"
				if fn.calls[0] >= 0 {
					inner = name(fn.calls[0], fn.calls[1]) + "(sum)"
				}
				return fmt.Sprintf("\nexport function %s(n: %s): %s {\n  let sum = n * %d + %d\n  if (sum > 100000) sum -= 100000\n  return %s\n}\n", name(m, f), number, number, fn.factor, fn.offset, inner)
			}
			for i := range modules {
				save(filepath.Join(folder, fmt.Sprintf("m%d.%s", i, extension)), render(modules, i, head, body))
			}
			last := len(modules) - 1
			var text string
			if last < 0 {
				text = fmt.Sprintf("function twice(n: %s): %s { return n + n }\n", number, number)
			} else {
				save(filepath.Join(folder, "twice."+extension), fmt.Sprintf("export function twice(n: %s): %s { return n + n }\n", number, number))
				text = fmt.Sprintf("import { %s } from \"./m%d\"\nimport { twice } from \"./twice\"\n", name(last, 0), last)
				text += fmt.Sprintf("%s(%s(1))\n", void, name(last, 0))
			}
			return text + fmt.Sprintf("const answer = twice(21)\n%s(answer)\n", void)
		}
	}

	return map[string]language{
		"amy": {
			id: "amy", extension: "amy", mismatch: `expected i64, found string`, hover: "twice(n: i64): i64",
			write:    script("amy", "i64", "print"),
			callLine: "const answer = twice(", typed: "const more = twice(\"4\")", prefixDeclaration: "function ",
		},
		"typescript": {
			id: "typescript", extension: "ts", mismatch: `not assignable to parameter of type 'number'`, hover: "twice(n: number): number",
			write: func(folder string, modules []module) string {
				save(filepath.Join(folder, "tsconfig.json"), "{ \"compilerOptions\": { \"strict\": true, \"module\": \"esnext\", \"moduleResolution\": \"bundler\", \"target\": \"esnext\", \"types\": [], \"noEmit\": true } }\n")
				return script("ts", "number", "console.log")(folder, modules)
			},
			callLine: "const answer = twice(", typed: "const more = twice(\"4\")", prefixDeclaration: "function ",
		},
		"go": {
			id: "go", extension: "go", mismatch: `cannot use "`, hover: "twice(n int64) int64",
			write: func(folder string, modules []module) string {
				save(filepath.Join(folder, "go.mod"), "module bench\n\ngo 1.26\n")
				body := func(m, f int, fn function) string {
					inner := "sum"
					if fn.calls[0] >= 0 {
						inner = fmt.Sprintf("m%d.S%s(sum)", fn.calls[0], name(fn.calls[0], fn.calls[1])[1:])
					}
					return fmt.Sprintf("\nfunc S%s(n int64) int64 {\n\tsum := n*%d + %d\n\tif sum > 100000 {\n\t\tsum -= 100000\n\t}\n\treturn %s\n}\n", name(m, f)[1:], fn.factor, fn.offset, inner)
				}
				for i := range modules {
					head := func(m int, _ []string) string { return fmt.Sprintf("import \"bench/m%d\"\n", m) }
					save(filepath.Join(folder, fmt.Sprintf("m%d/m%d.go", i, i)), fmt.Sprintf("package m%d\n\n", i)+render(modules, i, head, body))
				}
				last := len(modules) - 1
				if last < 0 {
					return "package main\n\nimport \"fmt\"\n\nfunc twice(n int64) int64 { return n + n }\n\nfunc main() {\n\tanswer := twice(21)\n\tfmt.Println(answer)\n}\n"
				}
				// A package can be split into files, so `twice` keeps its name and is still found in another file.
				save(filepath.Join(folder, "twice.go"), "package main\n\nfunc twice(n int64) int64 { return n + n }\n")
				return fmt.Sprintf("package main\n\nimport (\n\t\"fmt\"\n\n\t\"bench/m%d\"\n)\n\nfunc main() {\n\tfmt.Println(m%d.S%s(1))\n\tanswer := twice(21)\n\tfmt.Println(answer)\n}\n", last, last, name(last, 0)[1:])
			},
			callLine: "\tanswer := twice(", typed: "\tprintln(twice(\"4\"))", prefixDeclaration: "func ",
		},
		"rust": {
			id: "rust", extension: "rs", mismatch: `expected i64, found &`, hover: "fn twice(n: i64) -> i64",
			write: func(folder string, modules []module) string {
				save(filepath.Join(folder, "Cargo.toml"), "[package]\nname = \"bench\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n")
				save(filepath.Join(folder, "Cargo.lock"), "version = 4\n\n[[package]]\nname = \"bench\"\nversion = \"0.1.0\"\n")
				head := func(m int, names []string) string {
					return fmt.Sprintf("use crate::m%d::{%s};\n", m, list(names))
				}
				body := func(m, f int, fn function) string {
					inner := "sum"
					if fn.calls[0] >= 0 {
						inner = name(fn.calls[0], fn.calls[1]) + "(sum)"
					}
					return fmt.Sprintf("\npub fn %s(n: i64) -> i64 {\n    let mut sum = n * %d + %d;\n    if sum > 100000 {\n        sum -= 100000;\n    }\n    %s\n}\n", name(m, f), fn.factor, fn.offset, inner)
				}
				declared := ""
				for i := range modules {
					save(filepath.Join(folder, fmt.Sprintf("src/m%d.rs", i)), render(modules, i, head, body))
					declared += fmt.Sprintf("mod m%d;\n", i)
				}
				last := len(modules) - 1
				if last < 0 {
					return "fn twice(n: i64) -> i64 { n + n }\n\nfn main() {\n    let answer = twice(21);\n    println!(\"{}\", answer);\n}\n"
				}
				save(filepath.Join(folder, "src/twice.rs"), "pub fn twice(n: i64) -> i64 { n + n }\n")
				return fmt.Sprintf("%smod twice;\n\nuse crate::m%d::%s;\nuse crate::twice::twice;\n\nfn main() {\n    println!(\"{}\", %s(1));\n    let answer = twice(21);\n    println!(\"{}\", answer);\n}\n", declared, last, name(last, 0), name(last, 0))
			},
			callLine: "    let answer = twice(", typed: "    let more = twice(\"4\");", prefixDeclaration: "fn ",
		},
	}
}
