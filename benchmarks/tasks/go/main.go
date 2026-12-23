// The same as tasks.amy, with goroutines.
package main

import (
	"fmt"
	"os"
	"strconv"
	"time"
)

func fib(n int64) int64 {
	if n < 2 {
		return n
	}
	other := make(chan int64, 1)
	go func() { other <- fib(n - 2) }()
	return fib(n-1) + <-other
}

func child(seed uint32, i int64) uint32 {
	x := seed ^ (uint32(i)+1)*2654435769
	x ^= x >> 16
	x *= 2246822507
	x ^= x >> 13
	x *= 3266489909
	return x ^ x>>16
}

func nodes(seed uint32, depth, rounds int64) int64 {
	x := seed
	for i := int64(0); i < rounds; i++ {
		x = child(x, i)
	}
	if depth > 0 && x%1000 >= 248 {
		return 1
	}
	most := int64(4)
	if depth == 0 {
		most = 400
	}
	counts := make(chan int64, most)
	for i := int64(0); i < most; i++ {
		go func() { counts <- nodes(child(seed, i), depth+1, rounds) }()
	}
	all := int64(1)
	for i := int64(0); i < most; i++ {
		all += <-counts
	}
	return all
}

func skynet(from, size int64) int64 {
	if size == 1 {
		return from
	}
	parts := make(chan int64, 10)
	for i := int64(0); i < 10; i++ {
		go func() { parts <- skynet(from+i*(size/10), size/10) }()
	}
	all := int64(0)
	for i := 0; i < 10; i++ {
		all += <-parts
	}
	return all
}

func main() {
	start := time.Now()
	n, _ := strconv.ParseInt(os.Args[2], 10, 64)
	sum := int64(0)
	switch os.Args[1] {
	case "run", "thread":
		for i := int64(0); i < n; i++ {
			done := make(chan int64, 1)
			go func() { done <- i }()
			sum += <-done
		}
	case "fib":
		sum = fib(n)
	case "skynet":
		sum = skynet(0, n)
	default:
		sum = nodes(uint32(n), 0, 100)
	}
	fmt.Println(sum, time.Since(start).Nanoseconds())
}
