package collatz

import "core:fmt"

longest :: proc(limit: i64) -> (at: i64) {
	best: i64
	for i in 1 ..< limit {
		n, steps := i, i64(0)
		for n != 1 {
			if n % 2 == 0 do n /= 2
			else do n = 3 * n + 1
			steps += 1
		}
		if steps > best do best, at = steps, i
	}
	return
}

main :: proc() {
	fmt.println(longest(1_000_000))
}
