package main

import (
	"cmp"
	"fmt"
	"os"
	"slices"
	"strconv"
	"strings"
	"time"
)

type player struct {
	id, score int64
	name      string
}

func key(i int64) int64 { return i * 2654435761 % 4294967296 }

func measure(name string, items int64, prepare func(), work func() int64) {
	best, check := int64(1)<<62, int64(0)
	for round := 0; round < 7; round++ {
		prepare()
		start := time.Now()
		check = work()
		best = min(best, time.Since(start).Nanoseconds())
	}
	fmt.Println(name, check, float64(best)/float64(items))
}

func maps[K comparable](name string, keys, others []K, n int64) {
	times := int64(1)
	if n < 1000 {
		times = 100000 / n
	} else if n < 100000 {
		times = 20
	}
	all := n * times
	nothing := func() {}
	called := func(what string) string { return fmt.Sprintf("%s %s %d", name, what, n) }
	filled := func() map[K]int64 {
		fresh := map[K]int64{}
		for i := int64(0); i < n; i++ {
			fresh[keys[i]] = i
		}
		return fresh
	}
	measure(called("add"), all, nothing, func() (sum int64) {
		for t := int64(0); t < times; t++ {
			sum += int64(len(filled()))
		}
		return
	})
	m := filled()
	measure(called("find"), all, nothing, func() (sum int64) {
		for t := int64(0); t < times; t++ {
			for i := int64(0); i < n; i++ {
				sum += m[keys[(i*7919+13)%n]]
			}
		}
		return
	})
	measure(called("miss"), all, nothing, func() (sum int64) {
		for t := int64(0); t < times; t++ {
			for i := int64(0); i < n; i++ {
				if _, ok := m[others[(i*7919+13)%n]]; ok {
					sum++
				}
			}
		}
		return
	})
	measure(called("update"), all, nothing, func() int64 {
		for t := int64(0); t < times; t++ {
			for i := int64(0); i < n; i++ {
				m[keys[(i*7919+13)%n]]++
			}
		}
		return int64(len(m))
	})
	measure(called("walk"), all, nothing, func() (sum int64) {
		for t := int64(0); t < times; t++ {
			for _, value := range m {
				sum += value
			}
		}
		return sum % 1000
	})
	var full []map[K]int64
	measure(called("delete"), all, func() {
		full = nil
		for t := int64(0); t < times; t++ {
			full = append(full, filled())
		}
	}, func() (sum int64) {
		for t := int64(0); t < times; t++ {
			for i := int64(0); i < n; i++ {
				k := keys[(i*7919+13)%n]
				if _, ok := full[t][k]; ok {
					delete(full[t], k)
					sum++
				}
			}
		}
		return
	})
}

func freshKeys(keys []string, n int64) {
	times := int64(1)
	if n < 1000 {
		times = 100000 / n
	} else if n < 100000 {
		times = 20
	}
	m, starts, length := map[string]int64{}, []int{}, 0
	for i, k := range keys {
		m[k] = int64(i)
		starts = append(starts, length)
		length += len(k)
	}
	starts = append(starts, length)
	all := strings.Join(keys, "")
	measure(fmt.Sprintf("text find new %d", n), n*times, func() {}, func() (sum int64) {
		for t := int64(0); t < times; t++ {
			for i := int64(0); i < n; i++ {
				at := (i*7919 + 13) % n
				sum += m[all[starts[at]:starts[at+1]]]
			}
		}
		return
	})
}

func mapped[T, U any](xs []T, change func(T) U) []U {
	out := make([]U, len(xs))
	for i, x := range xs {
		out[i] = change(x)
	}
	return out
}

func filtered[T any](xs []T, test func(T) bool) []T {
	var out []T
	for _, x := range xs {
		if test(x) {
			out = append(out, x)
		}
	}
	return out
}

func reduced(xs []int64) (sum int64) {
	for _, x := range xs {
		sum += x
	}
	return
}

func main() {
	what := os.Args[1]
	n, _ := strconv.ParseInt(os.Args[2], 10, 64)
	var keys, others []int64
	for i := int64(0); i < n; i++ {
		keys = append(keys, key(i))
		others = append(others, key(i+n))
	}
	text := func(prefix string) func(int64) string {
		return func(k int64) string { return prefix + strconv.FormatInt(k, 10) }
	}
	if what == "numbers" {
		maps("number", keys, others, n)
		return
	} else if what == "texts" {
		texts := mapped(keys, text("key"))
		maps("text", texts, mapped(others, text("key")), n)
		freshKeys(texts, n)
		return
	}
	var fresh []int64
	again := func() { fresh = slices.Clone(keys) }
	called := func(what string) string { return fmt.Sprintf("%s %d", what, n) }
	triple := func(x int64) int64 { return x*3 + 1 }
	measure(called("map"), n, again, func() int64 { xs := mapped(fresh, triple); return xs[n-1] + int64(len(xs)) })
	measure(called("filter"), n, again, func() int64 { return int64(len(filtered(fresh, func(x int64) bool { return x%3 == 0 }))) })
	measure(called("reduce"), n, again, func() int64 { return reduced(fresh) % 1000 })
	measure(called("chain"), n, again, func() int64 { return reduced(filtered(mapped(fresh, triple), func(x int64) bool { return x%2 == 0 })) % 1000 })
	measure(called("texts"), n, again, func() int64 {
		return int64(len(filtered(mapped(fresh, text("n")), func(x string) bool { return len(x) > 10 })))
	})
	var xs []int64
	measure(called("sort numbers"), n, func() { xs = slices.Clone(keys) }, func() int64 {
		slices.SortStableFunc(xs, func(a, b int64) int { return cmp.Compare(a, b) })
		return xs[n/2]
	})
	players := mapped(keys, func(x int64) player { return player{x, x % 1000, text("player")(x)} })
	var ps []player
	measure(called("sort structs"), n, func() { ps = slices.Clone(players) }, func() int64 {
		slices.SortStableFunc(ps, func(a, b player) int { return cmp.Compare(a.score, b.score) })
		return ps[n/2].id
	})
	measure(called("sort by name"), n, func() { ps = slices.Clone(players) }, func() int64 {
		slices.SortStableFunc(ps, func(a, b player) int { return strings.Compare(a.name, b.name) })
		return ps[n/2].id
	})
}
