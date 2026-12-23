package main

import (
	"fmt"
	"os/exec"
	"path/filepath"
	"regexp"
	"strconv"
	"time"
)

// What is left after a batch of edits, when the server has nothing to do.
type settledState struct {
	Edits     int     `json:"edits"`
	ServerMB  float64 `json:"server_mb"` // the process that lives as long as the editor
	TreeMB    float64 `json:"tree_mb"`   // with the processes that wait for work
	Objects   int     `json:"live_objects,omitempty"`
	Bytes     int     `json:"live_bytes,omitempty"`
	Processes int     `json:"processes"`
	Seconds   float64 `json:"seconds"`
}

const roundsPerBatch, editsPerRound = 100, 5

// Equal batches of edits, each with names that no text had before. After every round, the text is as it was.
func (b *bench) soak(t tool, p *project, batches int) (states []settledState, err error) {
	c, err := b.ready(t, p)
	defer c.stop()
	if err != nil {
		return
	}
	pid := c.command.Process.Pid
	edits, began := 0, time.Now()
	quoted := span{p.argument.Start, position{p.argument.End.Line, p.argument.End.Character + 2}}
	for batch := 0; batch <= batches; batch++ {
		for round := range roundsPerBatch {
			if batch == 0 {
				break // only what was there before
			}
			id := batch*roundsPerBatch + round
			right := fmt.Sprintf("const unique_%d = %d", id, id)
			wrong := fmt.Sprintf("const broken_%d = = \"é😀\" (", id)
			line := p.lineEnd.Line + 1
			c.edit(span{p.lineEnd, p.lineEnd}, "\n"+right)
			c.edit(span{position{line, 0}, position{line, len(right)}}, wrong)
			if _, err = c.diagnostics("the mistake", func(d []diagnostic) bool { return !clear(d) }); err != nil {
				return
			}
			// Two UTF-16 units for the emoji and one for the letter.
			c.edit(span{p.lineEnd, position{line, len(wrong) - len("é😀") + 3}}, "")
			if _, err = c.diagnostics("no problems", clear); err != nil {
				return
			}
			c.edit(p.argument, "\"21\"")
			if _, err = c.diagnostics("the mismatch", p.mismatched); err != nil {
				return
			}
			c.edit(quoted, "21")
			if _, err = c.diagnostics("no problems", clear); err != nil {
				return
			}
			edits += editsPerRound
			if round%10 == 0 {
				uri := fileURI(filepath.Join(p.folder, fmt.Sprintf("other%d.%s", id, p.extension)))
				c.notify("textDocument/didOpen", object{"textDocument": object{"uri": uri, "languageId": c.language, "version": 1, "text": right}})
				if _, _, err = c.request("textDocument/hover", object{"textDocument": object{"uri": uri}, "position": position{0, 8}}); err != nil {
					return
				}
				c.notify("textDocument/didClose", object{"textDocument": object{"uri": uri}})
			}
		}
		time.Sleep(500 * time.Millisecond)
		s := settledState{Edits: edits, Seconds: time.Since(began).Seconds()}
		var commands []string
		s.TreeMB, _, commands = tree(pid)
		s.Processes = len(commands)
		if out, failed := exec.Command("ps", "-o", "rss=", "-p", strconv.Itoa(pid)).Output(); failed == nil {
			var kilobytes float64
			fmt.Sscan(string(out), &kilobytes)
			s.ServerMB = kilobytes / 1024
		}
		// Only macOS has this tool. It counts what the allocator has given out and not got back.
		if out, failed := exec.Command("heap", strconv.Itoa(pid)).Output(); failed == nil {
			if found := regexp.MustCompile(`All zones: (\d+) nodes \((\d+) bytes\)`).FindSubmatch(out); found != nil {
				s.Objects, _ = strconv.Atoi(string(found[1]))
				s.Bytes, _ = strconv.Atoi(string(found[2]))
			}
		}
		states = append(states, s)
	}
	return
}
