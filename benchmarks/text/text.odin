package text

import "core:fmt"
import "core:os"
import "core:strings"

main :: proc() {
	data, _ := os.read_entire_file(os.args[1], context.allocator)
	text := string(data)

	found, at := 0, 0
	for {
		next := strings.index(text[at:], "the")
		if next < 0 do break
		found += 1
		at += next + 1
	}
	fmt.println(found)

	replaced, _ := strings.replace_all(text, "an", "the")
	fmt.println(len(replaced))

	// The parts share the memory of the text, which is what Odin does, like Go; the others copy them.
	words := strings.split(text[:20_000_000], " ")
	longest := 0
	for word in words do longest = max(longest, len(word))
	fmt.println(len(words))
	fmt.println(longest)
}
