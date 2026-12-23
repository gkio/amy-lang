package main

import "fmt"

func sieve(limit int) int {
	composite := make([]bool, 0, limit)
	for i := 0; i < limit; i++ {
		composite = append(composite, false)
	}
	count := 0
	for i := 2; i < limit; i++ {
		if composite[i] {
			continue
		}
		count++
		for j := i * i; j < limit; j += i {
			composite[j] = true
		}
	}
	return count
}
func main() {
	total := 0
	for round := 0; round < 20; round++ {
		total += sieve(5000000 + round)
	}
	fmt.Println(total)
}
