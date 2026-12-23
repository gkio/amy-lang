package main

import (
	"fmt"
	"os"
	"strings"
)

func main() {
	data, _ := os.ReadFile(os.Args[1])
	text := string(data)
	found := 0
	for at := 0; ; {
		next := strings.Index(text[at:], "the")
		if next < 0 {
			break
		}
		found++
		at += next + 1
	}
	fmt.Println(found)
	fmt.Println(len(strings.ReplaceAll(text, "an", "the")))
	// The parts share the memory of the text, which is what Go does; the others copy them.
	words := strings.Split(text[:20000000], " ")
	longest := 0
	for _, word := range words {
		longest = max(longest, len(word))
	}
	fmt.Println(len(words))
	fmt.Println(longest)
}
