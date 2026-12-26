// Multiplies arrays of arrays, with the loops as they are usually written.
package matrix_

import "core:fmt"

filled :: proc(n: int, seed: i32) -> [][]i32 {
	x := seed
	rows := make([][]i32, n)
	for &row in rows {
		row = make([]i32, n)
		for &cell in row {
			x = x * 1103515245 + 12345
			cell = x >> 16 & 1023
		}
	}
	return rows
}

multiply :: proc(a, b, c: [][]i32, n: int) {
	for i in 0 ..< n {
		for k in 0 ..< n {
			for j in 0 ..< n do c[i][j] += a[i][k] * b[k][j]
		}
	}
}

main :: proc() {
	n := 512
	a, b := filled(n, 1), filled(n, 2)
	c := make([][]i32, n)
	for &row in c do row = make([]i32, n)
	for _ in 0 ..< 4 do multiply(a, b, c, n)
	sum: i64
	for row in c {
		for x in row do sum += i64(x)
	}
	fmt.println(sum)
}
