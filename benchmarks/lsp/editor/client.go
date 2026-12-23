package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"io"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"syscall"
	"time"
)

var patience = 60 * time.Second

func must(err error) {
	if err != nil {
		panic(err)
	}
}

type object = map[string]any

type position struct {
	Line      int `json:"line"`
	Character int `json:"character"`
}

type span struct {
	Start position `json:"start"`
	End   position `json:"end"`
}

type diagnostic struct {
	Range    span   `json:"range"`
	Severity int    `json:"severity"`
	Message  string `json:"message"`
}

type message struct {
	ID     json.RawMessage `json:"id"`
	Method string          `json:"method"`
	Params json.RawMessage `json:"params"`
	Result json.RawMessage `json:"result"`
	Error  json.RawMessage `json:"error"`
	at     time.Time
}

// A language server as an editor sees it: a process with two pipes. A message counts as received when its last byte is.
type client struct {
	command  *exec.Cmd
	in       io.WriteCloser
	incoming chan message
	started  time.Time
	next     int
	version  int
	uri      string
	language string
	stderr   *os.File
	// The problems of the main file that an editor would show now, and since when.
	problems []diagnostic
	since    time.Time
	// Whether the server wants to be asked for them. Some then tell nothing by themselves.
	pulls bool
	// Processor time with all children that it waited for, known after `stop`.
	seconds float64
	largest float64 // megabytes
}

func fileURI(path string) string { return (&url.URL{Scheme: "file", Path: path}).String() }

func start(command, environment []string, folder, language, main, log string) *client {
	c := &client{incoming: make(chan message, 4096), uri: fileURI(filepath.Join(folder, main)), language: language}
	c.command = exec.Command(command[0], command[1:]...)
	c.command.Dir = folder
	c.command.Env = append(os.Environ(), environment...)
	// Its own group, so that no child outlives it.
	c.command.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	stderr, err := os.Create(log)
	must(err)
	c.stderr, c.command.Stderr = stderr, stderr
	c.in, err = c.command.StdinPipe()
	must(err)
	out, err := c.command.StdoutPipe()
	must(err)
	c.started = time.Now()
	must(c.command.Start())
	go c.receive(bufio.NewReaderSize(out, 1<<16))
	return c
}

func (c *client) receive(from *bufio.Reader) {
	defer close(c.incoming)
	for {
		length := 0
		for {
			line, err := from.ReadString('\n')
			if err != nil {
				return
			}
			line = strings.TrimSpace(line)
			if line == "" {
				break
			}
			if name, value, _ := strings.Cut(line, ":"); strings.EqualFold(name, "content-length") {
				length, _ = strconv.Atoi(strings.TrimSpace(value))
			}
		}
		body := make([]byte, length)
		if _, err := io.ReadFull(from, body); err != nil {
			return
		}
		m := message{at: time.Now()}
		must(json.Unmarshal(body, &m))
		if m.Method != "" && m.ID != nil {
			c.answer(m)
			continue
		}
		c.incoming <- m
	}
}

// What a server asks its client. Nothing is configured, so that every server runs with its defaults.
func (c *client) answer(m message) {
	var result any
	if m.Method == "workspace/configuration" {
		var params struct{ Items []any }
		must(json.Unmarshal(m.Params, &params))
		result = make([]any, len(params.Items))
	}
	c.send(object{"jsonrpc": "2.0", "id": m.ID, "result": result})
}

func (c *client) send(m object) {
	body, err := json.Marshal(m)
	must(err)
	// One write, so that a server never sees half a message because of us.
	c.in.Write(append(fmt.Appendf(nil, "Content-Length: %d\r\n\r\n", len(body)), body...))
}

func (c *client) notify(method string, params any) {
	c.send(object{"jsonrpc": "2.0", "method": method, "params": params})
}

type failure struct{ what string }

func (f failure) Error() string { return f.what }

func (c *client) receiveOne(deadline <-chan time.Time, waiting string) (message, error) {
	select {
	case m, open := <-c.incoming:
		if !open {
			return m, failure{"the server ended while waiting for " + waiting}
		}
		if m.Method == "textDocument/publishDiagnostics" {
			c.keep(m)
		}
		return m, nil
	case <-deadline:
		return message{}, failure{"timed out waiting for " + waiting}
	}
}

// Sends a request and returns its answer. Notifications before it are dropped; whoever needs them waits for them.
func (c *client) request(method string, params any) (json.RawMessage, time.Time, error) {
	c.next++
	id := strconv.Itoa(c.next)
	c.send(object{"jsonrpc": "2.0", "id": c.next, "method": method, "params": params})
	deadline := time.After(patience)
	for {
		m, err := c.receiveOne(deadline, method)
		if err != nil {
			return nil, m.at, err
		}
		if string(m.ID) == id {
			if m.Error != nil {
				return nil, m.at, failure{method + ": " + string(m.Error)}
			}
			return m.Result, m.at, nil
		}
	}
}

func (c *client) keep(m message) {
	var params struct {
		URI         string
		Version     *int
		Diagnostics []diagnostic
	}
	must(json.Unmarshal(m.Params, &params))
	if same(params.URI, c.uri) && (params.Version == nil || *params.Version == c.version) {
		c.problems, c.since = params.Diagnostics, m.at
	}
}

// Waits until the shown problems satisfy `right`, and returns since when they do. A server need not publish again what
// did not change. So this only measures an edit if the problems before it were not right.
func (c *client) diagnostics(waiting string, right func([]diagnostic) bool) (time.Time, error) {
	if c.pulls {
		return c.pull(waiting, right)
	}
	deadline := time.After(patience)
	for c.since.IsZero() || !right(c.problems) {
		if m, err := c.receiveOne(deadline, waiting); err != nil {
			return m.at, err
		}
	}
	return c.since, nil
}

// Between a wrong answer and asking again. Servers get slower if they are asked all the time.
const pause = 10 * time.Millisecond

// Asks until the answer is right. A server may refuse while it is still loading.
func (c *client) pull(waiting string, right func([]diagnostic) bool) (time.Time, error) {
	for deadline := time.Now().Add(patience); time.Now().Before(deadline); time.Sleep(pause) {
		result, at, err := c.request("textDocument/diagnostic", object{"textDocument": object{"uri": c.uri}})
		if err != nil && strings.Contains(err.Error(), "ended") {
			return at, err
		}
		var report struct{ Items []diagnostic }
		if err == nil && json.Unmarshal(result, &report) == nil && right(report.Items) {
			return at, nil
		}
	}
	return time.Time{}, failure{"timed out waiting for " + waiting}
}

// Servers may write the same address differently.
func same(a, b string) bool {
	x, _ := url.PathUnescape(a)
	y, _ := url.PathUnescape(b)
	real := func(uri string) string {
		path := strings.TrimPrefix(uri, "file://")
		if resolved, err := filepath.EvalSymlinks(path); err == nil {
			return resolved
		}
		return path
	}
	return x == y || real(x) == real(y)
}

func (c *client) initialize(folder string) (time.Time, error) {
	result, at, err := c.request("initialize", object{
		"processId": os.Getpid(), "rootUri": fileURI(folder), "rootPath": folder,
		"workspaceFolders": []object{{"uri": fileURI(folder), "name": "bench"}},
		"capabilities": object{
			"workspace": object{"configuration": true, "workspaceFolders": true, "didChangeWatchedFiles": object{"dynamicRegistration": true}},
			"textDocument": object{
				"synchronization":    object{"didSave": true},
				"hover":              object{"contentFormat": []string{"markdown", "plaintext"}},
				"definition":         object{"linkSupport": false},
				"completion":         object{"completionItem": object{"snippetSupport": false}},
				"diagnostic":         object{"dynamicRegistration": false},
				"publishDiagnostics": object{"versionSupport": true, "relatedInformation": true},
			},
			"window": object{"workDoneProgress": true},
		},
	})
	if err == nil {
		var offered struct {
			Capabilities struct{ DiagnosticProvider json.RawMessage }
		}
		must(json.Unmarshal(result, &offered))
		c.pulls = offered.Capabilities.DiagnosticProvider != nil
		c.notify("initialized", object{})
	}
	return at, err
}

func (c *client) open(text string) {
	c.version = 1
	c.notify("textDocument/didOpen", object{"textDocument": object{"uri": c.uri, "languageId": c.language, "version": 1, "text": text}})
}

func (c *client) edit(at span, text string) {
	c.version++
	c.notify("textDocument/didChange", object{
		"textDocument":   object{"uri": c.uri, "version": c.version},
		"contentChanges": []object{{"range": at, "text": text}},
	})
}

func (c *client) at(p position) object {
	return object{"textDocument": object{"uri": c.uri}, "position": p}
}

// Ends the server as an editor does, and reports whether it left by itself.
func (c *client) stop() error {
	defer c.stderr.Close()
	_, _, err := c.request("shutdown", nil)
	c.notify("exit", nil)
	c.in.Close()
	done := make(chan error, 1)
	go func() { done <- c.command.Wait() }()
	select {
	case status := <-done:
		if err == nil {
			err = status
		}
		used := c.command.ProcessState.SysUsage().(*syscall.Rusage)
		c.seconds = (c.command.ProcessState.UserTime() + c.command.ProcessState.SystemTime()).Seconds()
		c.largest = float64(used.Maxrss) / (1 << 20)
		if runtime.GOOS == "linux" {
			c.largest *= 1024 // there it counts kilobytes
		}
	case <-time.After(10 * time.Second):
		err = failure{"still running 10 s after exit"}
	}
	syscall.Kill(-c.command.Process.Pid, syscall.SIGKILL)
	return err
}
