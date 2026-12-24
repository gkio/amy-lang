package main

import "fmt"

type Place struct{ x, y int64 }

func main() {
	visits := map[Place]int64{}
	state := int64(1)
	for i := 0; i < 4000000; i++ {
		state = (state*1103515245 + 12345) & 0x7FFFFFFF
		visits[Place{(state >> 8) % 200, (state >> 16) % 200}]++
	}
	var sum int64
	for x := int64(0); x < 200; x++ {
		for y := int64(0); y < 200; y++ {
			sum += visits[Place{x, y}] * (x*3 + y)
		}
	}
	fmt.Println(len(visits), sum)
}
