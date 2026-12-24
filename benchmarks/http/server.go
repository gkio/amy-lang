package main

import (
	"io"
	"net/http"
	"os"
	"runtime"
	"strconv"
)

// About 3 ms of work, for mixed.py.
func calculate() uint64 {
	x := uint64(88172645463325252)
	for i := 0; i < 1500000; i++ {
		x ^= x << 13
		x ^= x >> 7
		x ^= x << 17
	}
	return x >> 1
}

func main() {
	if os.Getenv("GOMAXPROCS") == "" {
		runtime.GOMAXPROCS(1) // One thread, like the other servers.
	}
	http.ListenAndServe("127.0.0.1:8107", http.HandlerFunc(func(answer http.ResponseWriter, request *http.Request) {
		answer.Header().Set("Content-Type", "text/plain; charset=utf-8")
		if request.URL.Path == "/hello" {
			io.WriteString(answer, "Hello, World!")
		} else if request.URL.Path == "/slow" {
			io.WriteString(answer, strconv.FormatUint(calculate(), 10))
		} else {
			answer.WriteHeader(404)
			io.WriteString(answer, "Not found")
		}
	}))
}
