package wc

import "core:fmt"
import "core:os"

main :: proc() {
	text, _ := os.read_entire_file(os.args[1], context.allocator)
	lines, words := 0, 0
	in_word := false
	for b in text {
		if b == '\n' do lines += 1
		space := b == ' ' || (b >= 9 && b <= 13)
		if in_word && space do words += 1
		in_word = !space
	}
	if in_word do words += 1
	fmt.println(lines, words, len(text), os.args[1])
}
