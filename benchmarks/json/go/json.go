// `json read|write|show <times> <file>`, with the standard library or with sonic.
package main

import (
	"fmt"
	"os"
	"strconv"
)

func check(err error) {
	if err != nil {
		panic(err)
	}
}

func main() {
	times, err := strconv.Atoi(os.Args[2])
	check(err)
	text, err := os.ReadFile(os.Args[3])
	check(err)
	bytes := 0
	if os.Args[1] == "read" {
		for range times {
			var root Root
			check(unmarshal(text, &root))
		}
	}
	var root Root
	check(unmarshal(text, &root))
	if os.Args[1] == "write" {
		for range times {
			out, err := marshal(&root)
			check(err)
			bytes += len(out)
		}
	}
	if os.Args[1] == "show" {
		out, err := marshal(&root)
		check(err)
		fmt.Println(string(out))
	} else {
		fmt.Println(bytes)
	}
}
