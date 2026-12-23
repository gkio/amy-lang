package main

import "fmt"

func main() {
	// In Go, `\x80` is a byte and not a character, so it takes `\u0080` here.
	fmt.Println("\x00\x1b\x7f\u0080\u00e9\u00ff|\x1b[38;5;196mred\x1b[0m|\U0001f600\u20ac" + "é€")
}
