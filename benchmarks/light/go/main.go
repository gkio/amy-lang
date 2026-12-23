// The same as `light.amy`, with goroutines.
package main

import (
	"fmt"
	"net"
	"os"
	"strconv"
	"sync"
	"time"
)

func start(n int) int {
	results := make([]int, n)
	var group sync.WaitGroup
	group.Add(n)
	for i := 0; i < n; i++ {
		go func() { results[i] = i; group.Done() }()
	}
	group.Wait()
	sum := 0
	for _, x := range results {
		sum += x
	}
	return sum
}

func compute(until time.Time) {
	for time.Now().Before(until) {
	}
}

func ping(n int, begin time.Time) int {
	there, back, result := make(chan int, 1), make(chan int, 1), make(chan int)
	go func() {
		compute(begin)
		for ball := range there {
			back <- ball
		}
	}()
	go func() {
		compute(begin)
		sum := 0
		for i := 0; i < n; i++ {
			there <- i
			sum += <-back
		}
		close(there)
		result <- sum
	}()
	return <-result
}

func many(n int) int {
	numbers := make(chan int, 128)
	var senders sync.WaitGroup
	for from := 0; from < 8; from++ {
		senders.Add(1)
		go func() {
			for i := from; i < n; i += 8 {
				numbers <- i
			}
			senders.Done()
		}()
	}
	go func() { senders.Wait(); close(numbers) }()
	result := make(chan int)
	go func() {
		sum := 0
		for number := range numbers {
			sum += number
		}
		result <- sum
	}()
	return <-result
}

func skynet(out chan int, number int, size int) {
	if size == 1 {
		out <- number
		return
	}
	sums := make(chan int, 10)
	sum := 0
	for i := 0; i < 10; i++ {
		go skynet(sums, number+i*(size/10), size/10)
	}
	for i := 0; i < 10; i++ {
		sum += <-sums
	}
	out <- sum
}

func wait(n int) int {
	results := make([]int, n)
	var group sync.WaitGroup
	group.Add(n)
	for i := 0; i < n; i++ {
		go func() { time.Sleep(time.Second); results[i] = i; group.Done() }()
	}
	group.Wait()
	sum := 0
	for _, x := range results {
		sum += x
	}
	return sum
}

func echo(connection net.Conn) {
	defer connection.Close()
	text := make([]byte, 16384)
	for {
		count, err := connection.Read(text)
		if err != nil {
			return
		}
		connection.Write(text[:count])
	}
}

func connections(n int) int {
	ear, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		panic(err)
	}
	sums := make(chan int)
	for i := 0; i < 64; i++ {
		go func() {
			connection, err := net.Dial("tcp", ear.Addr().String())
			if err != nil {
				panic(err)
			}
			defer connection.Close()
			said, heard, bytes := make([]byte, 64), make([]byte, 16384), 0
			for i := 0; i < n/64; i++ {
				connection.Write(said)
				for got := 0; got < 64; {
					count, err := connection.Read(heard)
					if err != nil {
						panic(err)
					}
					got += count
					bytes += count
				}
			}
			sums <- bytes
		}()
	}
	for i := 0; i < 64; i++ {
		connection, err := ear.Accept()
		if err != nil {
			panic(err)
		}
		go echo(connection)
	}
	sum := 0
	for i := 0; i < 64; i++ {
		sum += <-sums
	}
	return sum
}

func main() {
	n, _ := strconv.Atoi(os.Args[2])
	begin := time.Now()
	result := 0
	switch os.Args[1] {
	case "start":
		result = start(n)
	case "ping":
		result = ping(n, begin)
	case "apart":
		result = ping(n, begin.Add(20*time.Millisecond))
	case "many":
		result = many(n)
	case "skynet":
		sum := make(chan int, 1)
		go skynet(sum, 0, n)
		result = <-sum
	case "wait":
		result = wait(n)
	case "echo":
		result = connections(n)
	}
	// What the tasks of `apart` do before they begin is not part of it.
	if os.Args[1] == "apart" {
		begin = begin.Add(20 * time.Millisecond)
	}
	fmt.Println(result, time.Since(begin).Nanoseconds())
}
