// Measures language servers the way an editor uses them: over their pipes, waiting for the right answer. An answer that
// is missing, wrong or late counts as a failure and never as a time.
//
//	go run . -tools <folder> -amy <binary> -out <folder> [-only amy,go] [-starts 20] [-sessions 5] [-requests 100]
package main

import (
	"encoding/json"
	"flag"
	"fmt"
	"math"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"time"
)

type tool struct {
	name        string
	language    string
	command     []string
	environment []string
	cache       string // a folder the server keeps results in between starts
}

// Everything measured of one scenario in one session.
type series struct {
	Tool     string    `json:"tool"`
	Files    int       `json:"files"`
	Scenario string    `json:"scenario"`
	Session  int       `json:"session"`
	Ms       []float64 `json:"ms"`
	Failures []string  `json:"failures,omitempty"`
}

type memory struct {
	Tool      string   `json:"tool"`
	Files     int      `json:"files"`
	Idle      float64  `json:"idle_mb"`
	Peak      float64  `json:"peak_mb"`
	Largest   float64  `json:"largest_process_mb"` // the peak of the server or of a process it waited for, from the system and not from samples
	Closed    float64  `json:"closed_mb"`
	CPU       float64  `json:"cpu_seconds"`
	Processes []string `json:"processes"`
}

type project struct {
	language
	folder, main string
	text, broken string
	argument     span // the 21
	call         position
	lineEnd      position
	declared     string // the file that declares `twice`
	declaration  position
	Files        int
	Lines, Bytes int
}

func setUp(root string, l language, modules int, seed int64) *project {
	p := &project{language: l, folder: filepath.Join(root, fmt.Sprintf("%s-%d", l.id, modules)), main: "main." + l.extension}
	if l.id == "rust" {
		p.main = "src/main.rs"
	}
	must(os.RemoveAll(p.folder))
	p.text = l.write(p.folder, describe(modules, seed))
	save(filepath.Join(p.folder, p.main), p.text)
	folder, err := filepath.EvalSymlinks(p.folder)
	must(err)
	p.folder = folder

	for i, line := range strings.Split(p.text, "\n") {
		if strings.HasPrefix(line, l.callLine) {
			p.argument = span{position{i, len(l.callLine)}, position{i, len(l.callLine) + 2}}
			p.call = position{i, len(l.callLine) - 3}
			p.lineEnd = position{i, len(line)}
		}
	}
	p.broken = strings.Replace(p.text, l.callLine+"21", l.callLine+"\"21\"", 1)
	must(filepath.WalkDir(p.folder, func(path string, entry os.DirEntry, err error) error {
		if err != nil || entry.IsDir() || !strings.HasSuffix(path, "."+l.extension) {
			return err
		}
		text, err := os.ReadFile(path)
		must(err)
		p.Files++
		p.Bytes += len(text)
		p.Lines += strings.Count(string(text), "\n")
		for i, line := range strings.Split(string(text), "\n") {
			if at := strings.Index(line, l.prefixDeclaration+"twice("); at >= 0 {
				p.declared, p.declaration = path, position{i, at + len(l.prefixDeclaration)}
			}
		}
		return nil
	}))
	return p
}

// ---- what a right answer is ----

func (p *project) mismatched(problems []diagnostic) bool {
	return slices.ContainsFunc(problems, func(d diagnostic) bool { return strings.Contains(d.Message, p.mismatch) })
}

func clear(problems []diagnostic) bool {
	return !slices.ContainsFunc(problems, func(d diagnostic) bool { return d.Severity == 1 })
}

func (p *project) hovered(result json.RawMessage) bool {
	var hover struct{ Contents any }
	json.Unmarshal(result, &hover)
	return strings.Contains(fmt.Sprint(hover.Contents), p.hover)
}

func (p *project) defined(result json.RawMessage) bool {
	var places []struct {
		URI   string
		Range span
	}
	if json.Unmarshal(result, &places) != nil {
		places = make([]struct {
			URI   string
			Range span
		}, 1)
		json.Unmarshal(result, &places[0])
	}
	return len(places) == 1 && same(places[0].URI, fileURI(p.declared)) && places[0].Range.Start == p.declaration
}

func completed(result json.RawMessage) bool {
	type item struct{ Label string }
	var list struct{ Items []item }
	if json.Unmarshal(result, &list) != nil {
		json.Unmarshal(result, &list.Items)
	}
	found := 0
	for _, i := range list.Items {
		if i.Label == "twice" || strings.HasPrefix(i.Label, "twice(") {
			found++
		}
	}
	return found == 1
}

// ---- scenarios ----

type bench struct {
	measured []*series
	logs     string
}

func (b *bench) add(t tool, p *project, scenario string, session int, from, to time.Time, err error) bool {
	at := slices.IndexFunc(b.measured, func(s *series) bool {
		return s.Tool == t.name && s.Files == p.Files && s.Scenario == scenario && s.Session == session
	})
	if at < 0 {
		at = len(b.measured)
		b.measured = append(b.measured, &series{Tool: t.name, Files: p.Files, Scenario: scenario, Session: session, Ms: []float64{}})
	}
	s := b.measured[at]
	if err != nil {
		s.Failures = append(s.Failures, err.Error())
		fmt.Printf("  %s, %d files, %s: %v\n", t.name, p.Files, scenario, err)
	} else {
		s.Ms = append(s.Ms, float64(to.Sub(from).Microseconds())/1e3)
	}
	return err == nil
}

func (b *bench) launch(t tool, p *project) *client {
	return start(t.command, t.environment, p.folder, p.id, p.main, filepath.Join(b.logs, t.name+".log"))
}

// Asks until the answer is right, as someone hovering again would.
func (p *project) firstHover(c *client) (time.Time, error) {
	for deadline := time.Now().Add(patience); ; {
		result, at, err := c.request("textDocument/hover", c.at(p.call))
		if err == nil && p.hovered(result) {
			return at, nil
		}
		if _, ended := err.(failure); ended && strings.Contains(err.Error(), "ended") || time.Now().After(deadline) {
			return at, failure{"no right hover"}
		}
		time.Sleep(pause)
	}
}

// A new process, and a file with a mistake in it.
func (b *bench) start(t tool, p *project, session int, suffix string) {
	c := b.launch(t, p)
	at, err := c.initialize(p.folder)
	if b.add(t, p, "start to initialize"+suffix, session, c.started, at, err) {
		opened := time.Now()
		c.open(p.broken)
		at, err = p.firstHover(c)
		b.add(t, p, "start to first right hover"+suffix, session, c.started, at, err)
		at, err = c.diagnostics("the first diagnostic", p.mismatched)
		b.add(t, p, "open to first diagnostic"+suffix, session, opened, at, err)
	}
	if err := c.stop(); err != nil {
		b.add(t, p, "stop"+suffix, session, c.started, c.started, err)
	}
}

const settled = 2 * time.Second

// Starts a server and waits until it knows the project.
func (b *bench) ready(t tool, p *project) (*client, error) {
	c := b.launch(t, p)
	_, err := c.initialize(p.folder)
	if err == nil {
		c.open(p.broken)
		_, err = p.firstHover(c)
	}
	if err == nil {
		_, err = c.diagnostics("the first diagnostic", p.mismatched)
	}
	if err == nil {
		c.edit(span{p.argument.Start, position{p.argument.End.Line, p.argument.End.Character + 2}}, "21")
		_, err = c.diagnostics("a clean start", clear)
	}
	// Some servers answer once and then load the project again. Ready is who stays right for a while.
	for right, deadline := time.Now(), time.Now().Add(patience); err == nil && time.Since(right) < settled; {
		result, _, failed := c.request("textDocument/hover", c.at(p.call))
		if failed != nil || !p.hovered(result) {
			right = time.Now()
		}
		if time.Now().After(deadline) {
			err = failure{"never settled"}
		}
		time.Sleep(20 * time.Millisecond)
	}
	return c, err
}

// How long a session edits at most. typescript-language-server waits about a third of a second before it looks for
// mistakes, so it gets fewer than the wanted number of edits.
const enough = 25 * time.Second

func (b *bench) warm(t tool, p *project, session, requests int) {
	c, err := b.ready(t, p)
	defer c.stop()
	if err != nil {
		b.add(t, p, "warm session", session, c.started, c.started, err)
		return
	}
	// The first rounds of everything warm the server up and are not kept.
	const warmUp = 10
	ask := func(scenario, method string, right func(json.RawMessage) bool) {
		for i := range warmUp + requests {
			from := time.Now()
			result, at, err := c.request(method, c.at(p.call))
			if err == nil && !right(result) {
				err = failure{"wrong answer: " + string(result)}
			}
			if i >= warmUp && !b.add(t, p, scenario, session, from, at, err) {
				return
			}
		}
	}
	ask("hover", "textDocument/hover", p.hovered)
	ask("definition", "textDocument/definition", p.defined)

	line := strings.Repeat(" ", len(p.callLine)-len(strings.TrimLeft(p.callLine, " \t")))
	cursor := position{p.lineEnd.Line + 1, len(line) + 3}
	for i := range warmUp + requests {
		from := time.Now()
		c.edit(span{p.lineEnd, p.lineEnd}, "\n"+line+"twi")
		result, at, err := c.request("textDocument/completion", c.at(cursor))
		if err == nil && !completed(result) {
			err = failure{"wrong answer: " + string(result[:min(len(result), 300)])}
		}
		c.edit(span{p.lineEnd, cursor}, "")
		if i >= warmUp && !b.add(t, p, "type and complete", session, from, at, err) {
			break
		}
	}
	if _, err := c.diagnostics("no problems after completing", clear); err != nil {
		b.add(t, p, "clear after completing", session, c.started, c.started, err)
		return
	}

	quoted := span{p.argument.Start, position{p.argument.End.Line, p.argument.End.Character + 2}}
	for i, end := 0, time.Now().Add(enough); i < warmUp+requests && time.Now().Before(end); i++ {
		from := time.Now()
		c.edit(p.argument, "\"21\"")
		at, err := c.diagnostics("the mismatch", p.mismatched)
		if i >= warmUp && !b.add(t, p, "edit to matching error", session, from, at, err) || err != nil {
			return
		}
		from = time.Now()
		c.edit(quoted, "21")
		at, err = c.diagnostics("no problems", clear)
		if i >= warmUp && !b.add(t, p, "fix to clear", session, from, at, err) || err != nil {
			return
		}
	}

	// Someone types a statement with a mistake, 15 ms from key to key. Counts from the last key.
	for range 10 {
		c.edit(span{p.lineEnd, p.lineEnd}, "\n")
		var from time.Time
		for i, key := range p.typed {
			time.Sleep(15 * time.Millisecond)
			from = time.Now()
			c.edit(span{position{p.lineEnd.Line + 1, i}, position{p.lineEnd.Line + 1, i}}, string(key))
		}
		at, err := c.diagnostics("the mismatch after typing", p.mismatched)
		if !b.add(t, p, "typing burst to right error", session, from, at, err) {
			return
		}
		c.edit(span{p.lineEnd, position{p.lineEnd.Line + 1, len(p.typed)}}, "")
		if _, err := c.diagnostics("no problems", clear); err != nil {
			return
		}
	}
}

// Resident memory of a process and everything it started. Pages they share count for each of them.
func tree(root int) (megabytes, seconds float64, commands []string) {
	out, err := exec.Command("ps", "-axo", "pid=,ppid=,rss=,time=,comm=").Output()
	must(err)
	inside := map[int]bool{root: true}
	type row struct {
		pid, parent, kilobytes int
		time, command          string
	}
	var rows []row
	for _, line := range strings.Split(strings.TrimSpace(string(out)), "\n") {
		var r row
		fmt.Sscan(line, &r.pid, &r.parent, &r.kilobytes, &r.time)
		r.command = strings.Join(strings.Fields(line)[4:], " ")
		rows = append(rows, r)
	}
	for grown := true; grown; {
		grown = false
		for _, r := range rows {
			if inside[r.parent] && !inside[r.pid] {
				inside[r.pid], grown = true, true
			}
		}
	}
	for _, r := range rows {
		if inside[r.pid] {
			megabytes += float64(r.kilobytes) / 1024
			parts := strings.Split(strings.ReplaceAll(r.time, "-", ":"), ":")
			total := 0.0
			for _, part := range parts {
				var n float64
				fmt.Sscan(part, &n)
				total = total*60 + n
			}
			seconds += total
			commands = append(commands, filepath.Base(r.command))
		}
	}
	return
}

// Each sample takes about 10 ms itself.
const samplingInterval = 25 * time.Millisecond

// How long edits go on, one after the other, while memory is sampled.
const busy = 5 * time.Second

func (b *bench) memory(t tool, p *project) (m memory, err error) {
	m = memory{Tool: t.name, Files: p.Files}
	c, err := b.ready(t, p)
	if err != nil {
		c.stop()
		return
	}
	pid := c.command.Process.Pid
	time.Sleep(2 * time.Second)
	m.Idle, _, _ = tree(pid)
	stop, stopped := make(chan bool), make(chan bool)
	go func() {
		for tick := time.Tick(samplingInterval); ; {
			select {
			case <-stop:
				close(stopped)
				return
			case <-tick:
				now, _, _ := tree(pid)
				m.Peak = max(m.Peak, now)
			}
		}
	}()
	quoted := span{p.argument.Start, position{p.argument.End.Line, p.argument.End.Character + 2}}
	for end := time.Now().Add(busy); time.Now().Before(end); {
		c.edit(p.argument, "\"21\"")
		if _, err = c.diagnostics("the mismatch", p.mismatched); err != nil {
			break
		}
		c.edit(quoted, "21")
		if _, err = c.diagnostics("no problems", clear); err != nil {
			break
		}
	}
	close(stop)
	<-stopped
	c.notify("textDocument/didClose", object{"textDocument": object{"uri": c.uri}})
	time.Sleep(2 * time.Second)
	m.Closed, m.CPU, m.Processes = tree(pid)
	// The tree has no processes that ended before, and the end has none that nobody waited for.
	c.stop()
	m.CPU, m.Largest = max(m.CPU, c.seconds), c.largest
	return
}

// ---- results ----

// The smallest value that at least this part of them does not exceed.
func percentile(sorted []float64, p float64) float64 {
	return sorted[int(math.Ceil(float64(len(sorted))*p))-1]
}

func summary(measured []*series) string {
	var out strings.Builder
	out.WriteString("| files | scenario | server | n | median ms | p95 ms | max ms | medians of sessions | failed |\n| ---: | --- | --- | ---: | ---: | ---: | ---: | --- | ---: |\n")
	// One row for all sessions, and the servers side by side.
	sorted := slices.Clone(measured)
	order := func(s *series) string { return fmt.Sprintf("%06d %s %s", s.Files, s.Scenario, s.Tool) }
	slices.SortStableFunc(sorted, func(a, b *series) int { return strings.Compare(order(a), order(b)) })
	for len(sorted) > 0 {
		first := sorted[0]
		n := 0
		for n < len(sorted) && order(sorted[n]) == order(first) {
			n++
		}
		var all, medians []float64
		failed := 0
		for _, s := range sorted[:n] {
			failed += len(s.Failures)
			if len(s.Ms) > 0 {
				all = append(all, s.Ms...)
				medians = append(medians, percentile(slices.Sorted(slices.Values(s.Ms)), 0.5))
			}
		}
		sorted = sorted[n:]
		fmt.Fprintf(&out, "| %d | %s | %s | %d ", first.Files, first.Scenario, first.Tool, len(all))
		if len(all) == 0 {
			out.WriteString("| – | – | – | – ")
		} else {
			slices.Sort(all)
			fmt.Fprintf(&out, "| %.2f | %.2f | %.2f | %.2f–%.2f ", percentile(all, 0.5), percentile(all, 0.95), all[len(all)-1], slices.Min(medians), slices.Max(medians))
		}
		fmt.Fprintf(&out, "| %d |\n", failed)
	}
	return out.String()
}

func main() {
	tools := flag.String("tools", "", "folder with gopls and typescript-language-server")
	amy := flag.String("amy", "", "the amy binary")
	out := flag.String("out", "", "folder for the results")
	work := flag.String("work", "", "folder for the generated projects")
	only := flag.String("only", "", "names of tools, separated by commas")
	starts := flag.Int("starts", 20, "new processes per tool and size")
	sessionCount := flag.Int("sessions", 5, "warm sessions per tool and size")
	requests := flag.Int("requests", 100, "requests per operation and session")
	large := flag.Int("large", 98, "modules of the large project, which has two more files")
	flag.DurationVar(&patience, "patience", patience, "how long to wait for a right answer")
	seed := flag.Int64("seed", 1, "seed of the projects")
	batches := flag.Int("soak", 20, "batches of 500 edits for amy")
	repository := flag.String("repository", ".", "where amy comes from")
	flag.Parse()
	for _, folder := range []*string{tools, amy, out, work, repository} {
		path, err := filepath.Abs(*folder)
		must(err)
		*folder = path
	}
	must(os.MkdirAll(*out, 0o755))
	b := &bench{logs: filepath.Join(*work, "logs")}
	must(os.MkdirAll(b.logs, 0o755))

	goCache := filepath.Join(*work, "gopls-cache")
	server := filepath.Join(*tools, "ts/node_modules/typescript-language-server/lib/cli.mjs")
	all := []tool{
		{name: "amy", language: "amy", command: []string{*amy, "lsp"}},
		{name: "rust-analyzer", language: "rust", command: []string{"rust-analyzer"}},
		{name: "gopls", language: "go", command: []string{filepath.Join(*tools, "bin/gopls")}, environment: []string{"GOPLSCACHE=" + goCache}, cache: goCache},
		{name: "typescript on bun", language: "typescript", command: []string{"bun", "--bun", server, "--stdio"}},
	}
	if *only != "" {
		names := strings.Split(*only, ",")
		all = slices.DeleteFunc(all, func(t tool) bool { return !slices.Contains(names, strings.ReplaceAll(t.name, " ", "-")) })
	}
	kinds := languages()
	projects := map[string][]*project{}
	for _, t := range all {
		for _, modules := range []int{0, *large} {
			p := setUp(*work, kinds[t.language], modules, *seed)
			projects[t.name] = append(projects[t.name], p)
			fmt.Printf("%s: %d files, %d lines, %d bytes\n", t.name, p.Files, p.Lines, p.Bytes)
		}
	}
	info := machine(*amy, *repository, all)
	began := time.Now()
	// Every round takes the tools in another order, so that none always runs after the same one.
	rotated := func(round int) []tool {
		order := slices.Clone(all)
		for range round % len(order) {
			order = append(order[1:], order[0])
		}
		return order
	}
	for size := range 2 {
		for i := range *starts {
			for _, t := range rotated(i) {
				b.start(t, projects[t.name][size], i, "")
			}
		}
		for i := range min(*starts, 5) {
			for _, t := range rotated(i) {
				if t.cache != "" {
					must(os.RemoveAll(t.cache))
					b.start(t, projects[t.name][size], i, ", empty cache")
				}
			}
		}
		for i := range *sessionCount {
			for _, t := range rotated(i) {
				b.warm(t, projects[t.name][size], i, *requests)
			}
		}
		fmt.Printf("size %d done after %v\n", size+1, time.Since(began).Round(time.Second))
	}
	var memories []memory
	for size := range 2 {
		for _, t := range all {
			m, err := b.memory(t, projects[t.name][size])
			if err != nil {
				fmt.Printf("  %s: memory: %v\n", t.name, err)
				continue
			}
			memories = append(memories, m)
		}
	}
	var states []settledState
	if all[0].name == "amy" && *batches > 0 {
		var err error
		if states, err = b.soak(all[0], projects["amy"][0], *batches); err != nil {
			fmt.Printf("  amy: soak: %v\n", err)
		}
	}
	info["load after"] = machine(*amy, *repository, nil)["load"]
	sizes := map[string]any{}
	for name, ps := range projects {
		for _, p := range ps {
			sizes[fmt.Sprintf("%s, %d files", name, p.Files)] = object{"files": p.Files, "lines": p.Lines, "bytes": p.Bytes}
		}
	}
	raw, err := json.Marshal(object{"machine": info, "soak": states, "seed": *seed, "sampling_ms": samplingInterval.Milliseconds(), "cores": runtime.NumCPU(), "projects": sizes, "memory": memories, "measured": b.measured})
	must(err)
	must(os.WriteFile(filepath.Join(*out, "editor.json"), raw, 0o644))
	report := summary(b.measured) + "\n| files | server | idle MB | peak MB | after closing MB | largest process it waited for MB | CPU s | processes |\n| ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |\n"
	for _, m := range memories {
		var names []string
		for _, command := range m.Processes {
			names = append(names, command)
		}
		report += fmt.Sprintf("| %d | %s | %.1f | %.1f | %.1f | %.1f | %.2f | %s |\n", m.Files, m.Tool, m.Idle, m.Peak, m.Closed, m.Largest, m.CPU, strings.Join(names, ", "))
	}
	report += "\n| edits | server MB | with idle processes MB | live objects | live KB |\n| ---: | ---: | ---: | ---: | ---: |\n"
	for _, s := range states {
		report += fmt.Sprintf("| %d | %.2f | %.2f | %d | %.1f |\n", s.Edits, s.ServerMB, s.TreeMB, s.Objects, float64(s.Bytes)/1024)
	}
	must(os.WriteFile(filepath.Join(*out, "editor.md"), []byte(report), 0o644))
	fmt.Print(report)
}
