// Formats a file again and again: `go-bench <library> <samples> <rounds> <file> <out>`. See bench.amy.
package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"strconv"
	"syscall"
	"unicode/utf8"

	"github.com/tidwall/pretty"
)

func worked() int64 {
	var usage syscall.Rusage
	syscall.Getrusage(syscall.RUSAGE_SELF, &usage)
	return usage.Utime.Nano() + usage.Stime.Nano()
}

var options = &pretty.Options{Width: 0, Prefix: "", Indent: "  ", SortKeys: false}

func indent(text []byte) []byte {
	var out bytes.Buffer
	if err := json.Indent(&out, text, "", "  "); err != nil {
		panic(err)
	}
	if text[len(text)-1] != '\n' { // It keeps those at the end.
		out.WriteByte('\n')
	}
	return out.Bytes()
}

var formats = map[string]func([]byte) []byte{
	// Finds what is no JSON, but not what is no UTF-8.
	"indent": indent,
	"indent-strict": func(text []byte) []byte {
		if !utf8.Valid(text) {
			panic("no UTF-8")
		}
		return indent(text)
	},
	// Checks nothing.
	"pretty": func(text []byte) []byte { return pretty.PrettyOptions(text, options) },
	"pretty-strict": func(text []byte) []byte {
		if !utf8.Valid(text) || !json.Valid(text) {
			panic("no JSON")
		}
		return pretty.PrettyOptions(text, options)
	},
}

func main() {
	format := formats[os.Args[1]]
	samples, _ := strconv.Atoi(os.Args[2])
	rounds, _ := strconv.Atoi(os.Args[3])
	text, err := os.ReadFile(os.Args[4])
	if err != nil {
		panic(err)
	}
	var result []byte
	for range samples {
		start := worked()
		for range rounds {
			result = format(text)
		}
		fmt.Println(worked() - start)
	}
	if err := os.WriteFile(os.Args[5], result, 0o666); err != nil {
		panic(err)
	}
}
