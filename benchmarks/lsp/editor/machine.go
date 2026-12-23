package main

import (
	"os/exec"
	"strings"
)

// Where and with what the measurements were made. What a system does not have is missing. The results are public, so
// there is nothing in them that is about a person, such as the path of a home folder.
func machine(amy, repository string, tools []tool) map[string]string {
	commands := map[string][]string{
		"system":             {"uname", "-srm"},
		"macOS":              {"sw_vers", "-productVersion"},
		"processor":          {"sysctl", "-n", "machdep.cpu.brand_string"},
		"memory bytes":       {"sysctl", "-n", "hw.memsize"},
		"power":              {"pmset", "-g", "batt"},
		"load":               {"uptime"},
		"rustc":              {"rustc", "--version"},
		"go":                 {"go", "version"},
		"bun":                {"bun", "--version"},
		"amy revision":       {"git", "-C", repository, "describe", "--always", "--dirty", "--abbrev=40"},
		"amy binary SHA-256": {"shasum", "-a", "256", amy},
	}
	for _, t := range tools {
		switch t.name {
		case "gopls":
			commands["gopls"] = []string{t.command[0], "version"}
		case "rust-analyzer":
			commands["rust-analyzer"] = []string{t.command[0], "--version"}
		case "typescript on bun":
			commands["typescript-language-server"] = []string{t.command[0], t.command[1], t.command[2], "--version"}
		}
	}
	found := map[string]string{}
	for what, command := range commands {
		if out, err := exec.Command(command[0], command[1:]...).Output(); err == nil {
			line, _, _ := strings.Cut(string(out), "\n")
			found[what] = strings.TrimSpace(strings.TrimSuffix(line, amy))
		}
	}
	return found
}
