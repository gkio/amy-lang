package main

import (
	"fmt"
	"os"
)

func count(text []byte) (lines, words, bytes int) {
	inWord := false
	for _, b := range text {
		if b == '\n' {
			lines++
		}
		space := b == ' ' || (b >= 9 && b <= 13)
		if inWord && space {
			words++
		}
		inWord = !space
	}
	if inWord {
		words++
	}
	return lines, words, len(text)
}
func main() {
	text, _ := os.ReadFile(os.Args[1])
	lines, words, bytes := count(text)
	fmt.Println(lines, words, bytes, os.Args[1])
}
