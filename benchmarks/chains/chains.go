package main

import (
	"fmt"
	"iter"
	"os"
	"slices"
	"strconv"
)

func Map(s iter.Seq[int64], f func(int64) int64) iter.Seq[int64] {
	return func(yield func(int64) bool) { s(func(x int64) bool { return yield(f(x)) }) }
}
func Filter(s iter.Seq[int64], f func(int64) bool) iter.Seq[int64] {
	return func(yield func(int64) bool) { s(func(x int64) bool { return !f(x) || yield(x) }) }
}
func main() {
	n, _ := strconv.Atoi(os.Args[1])
	rounds, _ := strconv.Atoi(os.Args[2])
	xs := make([]int64, n)
	for i := range xs { xs[i] = int64(i) * 7919 & 0xFFFF }
	var total int64
	for r := 0; r < rounds; r++ {
		xs[0] = int64(r)
		for x := range Filter(Map(slices.Values(xs), func(x int64) int64 { return x * 3 }), func(x int64) bool { return x%2 == 0 }) { total += x }
	}
	fmt.Println(total)
}
