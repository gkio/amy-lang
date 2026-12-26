package sieve

import "core:fmt"

sieve :: proc(limit: int) -> (count: int) {
	composite: [dynamic]bool
	defer delete(composite)
	for _ in 0 ..< limit do append(&composite, false)
	for i in 2 ..< limit {
		if composite[i] do continue
		count += 1
		for j := i * i; j < limit; j += i do composite[j] = true
	}
	return
}

main :: proc() {
	total := 0
	for round in 0 ..< 20 do total += sieve(5_000_000 + round)
	fmt.println(total)
}
