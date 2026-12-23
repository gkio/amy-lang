// See calls.amy. cgo cannot call variadic functions, so there is no `calls.variadic`.
package main

/*
#cgo LDFLAGS: -lgamebench
#include <stdint.h>
int64_t add(int64_t a, int64_t b);
int64_t sum_fixed(int64_t a, double b, int64_t c, double d);
void visit(int64_t count, void (*f)(int64_t, int64_t *), int64_t *data);
void visitor(int64_t i, int64_t *data);
*/
import "C"

import (
	"fmt"
	"strings"
	"time"
)

//export visitor
func visitor(i C.int64_t, data *C.int64_t) { *data += i }

func measure(name string, items int, work func() int64) {
	var check int64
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

func main() {
	const n = 100000
	measure("calls.fixed", n, func() int64 {
		total := C.int64_t(0)
		for i := 0; i < n; i++ {
			total = C.add(total, C.int64_t(i))
		}
		return int64(total)
	})
	measure("calls.shim", n, func() int64 {
		total := C.int64_t(0)
		for i := 0; i < n; i++ {
			total += C.sum_fixed(C.int64_t(i), 2, 3, 4)
		}
		return int64(total)
	})
	measure("calls.callback", n, func() int64 {
		var total C.int64_t
		C.visit(n, (*[0]byte)(C.visitor), &total)
		return int64(total)
	})
}
