// See ends.amy. `defer` is the usual way. It only covers the goroutine that panics, not the others.
package main

import (
	"fmt"
	"os"
	"strings"
	"time"
)

func measure(name string, items int, work func() int) {
	check := 0
	warm := time.Now().Add(100 * time.Millisecond)
	for time.Now().Before(warm) {
		check = work()
	}
	var line strings.Builder
	for i := 0; i < 31; i++ {
		start := time.Now()
		check = work()
		fmt.Fprintf(&line, " %v", float64(time.Since(start).Nanoseconds())/float64(items))
	}
	fmt.Printf("%s %d%s\n", name, check, line.String())
}

//go:noinline
func bump(total *int) { *total++ }

func one(total *int) { defer bump(total) }

func four(total *int) {
	defer bump(total)
	defer bump(total)
	defer bump(total)
	defer bump(total)
}

func main() {
	if os.Args[1] != "scopes" {
		defer fmt.Fprintln(os.Stderr, "cleaned up")
		fmt.Fprintln(os.Stderr, "now")
		panic("on purpose")
	}
	const n = 100000
	for _, c := range []struct {
		name string
		work func(*int)
	}{{"ends.none", bump}, {"ends.one", one}, {"ends.four", four}} {
		measure(c.name, n, func() int {
			total := 0
			for i := 0; i < n; i++ {
				c.work(&total)
			}
			return total
		})
	}
}
