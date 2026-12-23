// Multiplies arrays of arrays, with the loops as they are usually written.
package main

import "fmt"

func matrix(n int, x int32) [][]int32 {
	rows := make([][]int32, n)
	for i := range rows {
		rows[i] = make([]int32, n)
		for j := range rows[i] {
			x = x*1103515245 + 12345
			rows[i][j] = x >> 16 & 1023
		}
	}
	return rows
}

func multiply(a, b, c [][]int32, n int) {
	for i := 0; i < n; i++ {
		for k := 0; k < n; k++ {
			for j := 0; j < n; j++ {
				c[i][j] += a[i][k] * b[k][j]
			}
		}
	}
}

func main() {
	n := 512
	a, b := matrix(n, 1), matrix(n, 2)
	c := make([][]int32, n)
	for i := range c {
		c[i] = make([]int32, n)
	}
	for round := 0; round < 4; round++ {
		multiply(a, b, c, n)
	}
	var sum int64
	for _, row := range c {
		for _, x := range row {
			sum += int64(x)
		}
	}
	fmt.Println(sum)
}
