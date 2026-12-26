package lines

import "core:fmt"

main :: proc() {
	for i in 0 ..< 2_000_000 do fmt.println(i, i * i)
}
