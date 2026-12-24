package main

import (
	"bufio"
	"bytes"
	"fmt"
	"io"
	"os"
	"runtime"
	"slices"
	"strconv"
	"sync"
)

var excluded = []string{"node_modules", "dist", "build", ".git", ".pnpm-store", ".worktrees", ".crush", ".turbo"}

type counts struct{ folders, files, failed int }

// A folder that anyone may open, and what was in it.
type folder struct {
	path, indent string
	parts        []part
}

// Some lines, and the folder whose content comes after them, if any.
type part struct {
	text  []byte
	below *folder
}

type writer interface {
	io.Writer
	io.StringWriter
}

// Writes what is in one folder. `leave` may take over the folders in it.
func show(path, indent string, n *counts, out writer, leave func(path, indent string) bool) {
	// Sorted by name.
	entries, err := os.ReadDir(path)
	if err != nil {
		fmt.Fprintf(out, "%s└── [%v]\n", indent, err)
		n.failed++
		return
	}
	entries = slices.DeleteFunc(entries, func(e os.DirEntry) bool { return e.IsDir() && slices.Contains(excluded, e.Name()) })
	for i, entry := range entries {
		branch, deeper := "├── ", "│   "
		if i == len(entries)-1 {
			branch, deeper = "└── ", "    "
		}
		out.WriteString(indent)
		out.WriteString(branch)
		out.WriteString(entry.Name())
		if entry.IsDir() {
			out.WriteString("/\n")
			n.folders++
			if path, indent := path+"/"+entry.Name(), indent+deeper; !leave(path, indent) {
				show(path, indent, n, out, leave)
			}
		} else {
			out.WriteString("\n")
			n.files++
		}
	}
}

func showWith(workers int, root string, n *counts, out writer) {
	runtime.GOMAXPROCS(workers)
	// Has room for one folder that waits to be opened.
	queue := make(chan *folder, 1)
	var open, group sync.WaitGroup
	found := make([]counts, workers)
	first := &folder{path: root}
	open.Add(1)
	queue <- first
	for w := range workers {
		group.Go(func() {
			var n counts
			for f := range queue {
				var text bytes.Buffer
				show(f.path, f.indent, &n, &text, func(path, indent string) bool {
					below := &folder{path: path, indent: indent}
					open.Add(1)
					select {
					case queue <- below:
						f.parts = append(f.parts, part{bytes.Clone(text.Bytes()), below})
						text.Reset()
						return true
					default:
						open.Done()
						return false
					}
				})
				f.parts = append(f.parts, part{text: text.Bytes()})
				open.Done()
			}
			found[w] = n
		})
	}
	open.Wait()
	close(queue)
	group.Wait()
	for _, more := range found {
		n.folders += more.folders
		n.files += more.files
		n.failed += more.failed
	}
	first.print(out)
}

func (f *folder) print(out writer) {
	for _, part := range f.parts {
		out.Write(part.text)
		if part.below != nil {
			part.below.print(out)
		}
	}
}

func main() {
	root, workers := ".", 1
	if len(os.Args) > 1 {
		root = os.Args[1]
	}
	if len(os.Args) > 2 {
		workers, _ = strconv.Atoi(os.Args[2])
	}
	out := bufio.NewWriterSize(os.Stdout, 65536)
	var n counts
	fmt.Fprintln(out, root)
	if workers == 1 {
		show(root, "", &n, out, func(string, string) bool { return false })
	} else {
		showWith(workers, root, &n, out)
	}
	fmt.Fprintf(out, "\n%d folders, %d files\n", n.folders, n.files)
	out.Flush()
	if n.failed > 0 {
		os.Exit(1)
	}
}
