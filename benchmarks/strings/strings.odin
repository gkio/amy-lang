package strings_

import "core:fmt"
import "core:strings"

main :: proc() {
	words: [dynamic]string
	for i in 0 ..< 3_000_000 do append(&words, fmt.aprintf("user-%d:%d", i % 1000, i))
	bytes, matches := 0, 0
	for word in words {
		bytes += len(word)
		if strings.has_prefix(word, "user-42") do matches += 1
	}
	fmt.println(bytes, matches)
}
