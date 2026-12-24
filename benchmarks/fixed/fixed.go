package main

import "fmt"

func digits(n int64) int64 {
	var buffer [24]byte
	at, rest := 24, n
	for {
		at--
		buffer[at] = byte(rest%10 + 48)
		rest /= 10
		if rest == 0 {
			break
		}
	}
	var sum int64
	for i := at; i < 24; i++ {
		sum = sum*3 + int64(buffer[i]) - 48
	}
	return sum & 0xFFFF
}

func main() {
	var total int64
	for i := int64(0); i < 30000000; i++ {
		total += digits(i * 7919)
	}
	fmt.Println(total)
}
