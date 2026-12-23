package main

import "fmt"

func longest(limit int64) int64 {
	var best, at int64
	for i := int64(1); i < limit; i++ {
		n, steps := i, int64(0)
		for n != 1 {
			if n%2 == 0 {
				n /= 2
			} else {
				n = 3*n + 1
			}
			steps++
		}
		if steps > best {
			best, at = steps, i
		}
	}
	return at
}
func main() { fmt.Print(longest(1000000)) }
