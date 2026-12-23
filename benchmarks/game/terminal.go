// See terminal.amy. run.py has set the terminal up already, since that needs a package here.
package main

import (
	"fmt"
	"os"
	"strconv"
	"strings"
	"time"
)

func draw(step int, frame []byte) []byte {
	frame = frame[:0]
	for row := 0; row < 50; row++ {
		frame = append(frame, "\x1b["...)
		frame = strconv.AppendInt(frame, int64(row+1), 10)
		frame = append(frame, ";1H"...)
		for column := 0; column < 160; column++ {
			if column%4 == 0 {
				frame = append(frame, "\x1b[48;5;"...)
				frame = strconv.AppendInt(frame, int64(16+(column+row*3+step)%200), 10)
				frame = append(frame, 'm')
			}
			frame = append(frame, " .:-=+*#%@"[(column*7+row+step)%10])
		}
	}
	return frame
}

func main() {
	if os.Args[1] == "keys" {
		key := make([]byte, 1)
		for {
			if n, err := os.Stdin.Read(key); n != 1 || err != nil || key[0] == 3 {
				return
			}
			os.Stdout.Write(key)
		}
	}
	count, _ := strconv.Atoi(os.Args[2])
	var frame []byte
	var formatting, writing strings.Builder
	bytes := 0
	for i := 0; i < count; i++ {
		start := time.Now()
		frame = draw(i, frame)
		between := time.Now()
		os.Stdout.Write(frame)
		end := time.Now()
		bytes += len(frame)
		fmt.Fprintf(&formatting, " %d", between.Sub(start).Nanoseconds())
		fmt.Fprintf(&writing, " %d", end.Sub(between).Nanoseconds())
	}
	fmt.Fprintf(os.Stderr, "terminal.format %d%s\nterminal.write %d%s\n", bytes, formatting.String(), bytes, writing.String())
}
