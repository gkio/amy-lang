// The document workload in Go. See trace.py for the format and ../../src/lsp/text.rs for what Amy does.
package main

import (
	"bytes"
	"fmt"
	"os"
	"sort"
	"strconv"
	"time"
	"unicode/utf8"
)

type text struct {
	content []byte
	starts  []uint32
}

func newText(content []byte) text {
	starts := make([]uint32, 1, len(content)/32+1)
	for i, b := range content {
		if b == '\n' || b == '\r' && (i+1 == len(content) || content[i+1] != '\n') {
			starts = append(starts, uint32(i+1))
		}
	}
	return text{content, starts}
}

func (t text) offset(line, character int) int {
	if line >= len(t.starts) {
		return len(t.content)
	}
	at, end := int(t.starts[line]), len(t.content)
	if line+1 < len(t.starts) {
		end = int(t.starts[line+1])
	}
	for units := 0; at < end && t.content[at] != '\n' && t.content[at] != '\r'; {
		r, size := utf8.DecodeRune(t.content[at:end])
		units++
		if r > 0xFFFF {
			units++
		}
		if units > character {
			break
		}
		at += size
	}
	return at
}

func (t text) character(offset int) (line, character int) {
	line = sort.Search(len(t.starts), func(i int) bool { return int(t.starts[i]) > offset }) - 1
	for at := int(t.starts[line]); at < offset; {
		r, size := utf8.DecodeRune(t.content[at:offset])
		character++
		if r > 0xFFFF {
			character++
		}
		at += size
	}
	return
}

func (t text) edit(from, to int, with []byte) text {
	content := make([]byte, 0, len(t.content)-(to-from)+len(with))
	content = append(append(append(content, t.content[:from]...), with...), t.content[to:]...)
	return newText(content)
}

type record struct {
	kind    byte
	numbers [5]int
	hash    uint64
	bytes   []byte
}

func read(path string) (records []record) {
	data, err := os.ReadFile(path)
	if err != nil {
		panic(err)
	}
	for len(data) > 0 {
		line, rest, _ := bytes.Cut(data, []byte("\n"))
		fields := bytes.Fields(line)
		r := record{kind: fields[0][0]}
		for i, field := range fields[1:] {
			if r.kind == 'C' && i == 1 {
				r.hash, _ = strconv.ParseUint(string(field), 16, 64)
			} else {
				r.numbers[i], _ = strconv.Atoi(string(field))
			}
		}
		if n := len(fields) - 2; r.kind == 'O' || r.kind == 'E' {
			r.bytes, rest = rest[:r.numbers[n]], rest[r.numbers[n]+1:]
		}
		records, data = append(records, r), rest
	}
	return
}

func hash(data []byte) uint64 {
	h := uint64(0xcbf29ce484222325)
	for _, b := range data {
		h = (h ^ uint64(b)) * 0x100000001b3
	}
	return h
}

func replay(records []record, check bool) (sum int) {
	var t text
	for _, r := range records {
		n := r.numbers
		switch r.kind {
		case 'O':
			t = newText(bytes.Clone(r.bytes))
		case 'E':
			from, to := t.offset(n[0], n[1]), t.offset(n[2], n[3])
			if from > to {
				panic("the wrong order")
			}
			t = t.edit(from, to, r.bytes)
		case 'Q':
			at := t.offset(n[0], n[1])
			line, character := t.character(at)
			if check && (at != n[2] || line != n[0] || character != n[3]) {
				panic(fmt.Sprintf("%d:%d is at %d (%d:%d) and not at %d (%d)", n[0], n[1], at, line, character, n[2], n[3]))
			}
			sum += at + character
		case 'C':
			if check && (len(t.content) != n[0] || hash(t.content) != r.hash) {
				panic("the final text is wrong")
			}
			sum += len(t.content)
			t = text{}
		}
	}
	return
}

func main() {
	records := read(os.Args[1])
	rounds, _ := strconv.Atoi(os.Args[2])
	expected := replay(records, true)
	for range rounds {
		from := time.Now()
		if replay(records, false) != expected {
			panic("another result")
		}
		fmt.Println(time.Since(from).Nanoseconds())
	}
}
