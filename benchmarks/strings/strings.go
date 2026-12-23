package main

import (
	"fmt"
	"strconv"
)

func main() {
	var words []string
	for i := 0; i < 3000000; i++ {
		words = append(words, "user-"+strconv.Itoa(i%1000)+":"+strconv.Itoa(i))
	}
	bytes, matches := 0, 0
	for _, word := range words {
		bytes += len(word)
		if word[:7] == "user-42" {
			matches++
		}
	}
	fmt.Println(bytes, matches)
}
