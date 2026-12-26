package sort

import "core:fmt"

quicksort :: proc(xs: []i64, low, high: int) {
	if low >= high do return
	pivot := xs[(low + high) / 2]
	i, j := low, high
	for i <= j {
		for xs[i] < pivot do i += 1
		for xs[j] > pivot do j -= 1
		if i <= j {
			xs[i], xs[j] = xs[j], xs[i]
			i += 1
			j -= 1
		}
	}
	quicksort(xs, low, j)
	quicksort(xs, i, high)
}

main :: proc() {
	xs: [dynamic]i64
	seed: i64 = 42
	for _ in 0 ..< 5_000_000 {
		seed = seed * 16807 % 2147483647
		append(&xs, seed)
	}
	quicksort(xs[:], 0, len(xs) - 1)
	check: i64
	for i := 0; i < len(xs); i += 1000 do check = (check * 31 + xs[i]) % 1000000007
	fmt.println(check)
}
