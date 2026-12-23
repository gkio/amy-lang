package main

import "fmt"

func main() {
	for i := int64(0); i < 2000000; i++ {
		fmt.Println(i, i*i)
	}
}
