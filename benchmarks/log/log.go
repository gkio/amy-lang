package main

import (
	"errors"
	"fmt"
	"log/slog"
	"os"
	"strconv"
)

type Point struct {
	X int
	Y float64
}
type User struct {
	Name   string
	Tags   []string
	Home   Point
	Scores map[string]int
}
type Team struct {
	Name  string
	Users []User
}

//go:noinline
func check(n int) (int, error) {
	if n >= 0 {
		return 0, errors.New("not a number")
	}
	return n, nil
}

func down(xs []int, n int) int {
	if n <= 1 {
		return xs[len(xs)+n]
	}
	return down(xs, n-1)*3 + 1
}

// What Amy and Rust write for a list. `fmt` has spaces only.
func list(xs []int) string {
	out := make([]byte, 0, 32)
	out = append(out, '[')
	for i, x := range xs {
		if i > 0 {
			out = append(out, ", "...)
		}
		out = strconv.AppendInt(out, int64(x), 10)
	}
	return string(append(out, ']'))
}

func main() {
	what := os.Args[1]
	count, _ := strconv.Atoi(os.Args[2])
	scores := []int{8, 13, 21}
	total := 0
	logger := slog.New(slog.NewTextHandler(os.Stderr, nil))
	switch what {
	case "nothing":
		for i := range count {
			total += scores[i%3]
		}
	case "disabled":
		for i := range count {
			logger.Debug("scores", "scores", scores)
			total += scores[i%3]
		}
	case "matched":
		start := "info  "
		if os.Getenv("STYLED") != "" {
			start = "\x1b[36minfo\x1b[0m  "
		}
		for i := range count {
			fmt.Fprintf(os.Stderr, "%sLoaded %d scores\n", start, i)
		}
	case "idiomatic":
		for i := range count {
			logger.Info("Loaded scores", "count", i)
		}
	case "small":
		for range count {
			total += len(list(scores))
		}
	case "small-idiomatic":
		for range count {
			total += len(fmt.Sprint(scores))
		}
	case "nested":
		team := Team{Name: "red"}
		for i := range 3 {
			team.Users = append(team.Users, User{"user " + strconv.Itoa(i), []string{"admin", "writer"}, Point{i, 0.5}, map[string]int{"first": i, "second": 21}})
		}
		for range count {
			total += len(fmt.Sprintf("%+v", team))
		}
		if count == 1 {
			fmt.Printf("%+v\n", team)
		}
	case "caught":
		for i := range count {
			n, err := check(i)
			if err != nil {
				n = len(err.Error())
			}
			total += n
		}
	case "uncaught":
		total = down(scores, count)
	}
	fmt.Println(total)
}
