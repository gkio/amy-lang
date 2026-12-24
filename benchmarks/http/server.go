package main

import (
	"io"
	"net/http"
	"os"
	"runtime"
)

func main() {
	if os.Getenv("GOMAXPROCS") == "" {
		runtime.GOMAXPROCS(1) // One thread, like the other servers.
	}
	http.ListenAndServe("127.0.0.1:8107", http.HandlerFunc(func(answer http.ResponseWriter, request *http.Request) {
		answer.Header().Set("Content-Type", "text/plain; charset=utf-8")
		if request.URL.Path == "/hello" {
			io.WriteString(answer, "Hello, World!")
		} else {
			answer.WriteHeader(404)
			io.WriteString(answer, "Not found")
		}
	}))
}
