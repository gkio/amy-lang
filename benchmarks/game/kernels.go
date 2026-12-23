// See kernels.amy.
package main

import (
	"fmt"
	"math"
	"os"
	"strconv"
	"strings"
	"time"
)

const samples = 31

func measure(name string, items int, work func() float64) {
	check := 0.0
	warm := time.Now().Add(100 * time.Millisecond)
	for time.Now().Before(warm) {
		check = work()
	}
	var line strings.Builder
	for i := 0; i < samples; i++ {
		start := time.Now()
		check = work()
		took := time.Since(start).Nanoseconds()
		fmt.Fprintf(&line, " %v", float64(took)/float64(items))
	}
	fmt.Printf("%s %s%s\n", name, strconv.FormatFloat(check, 'g', -1, 64), line.String())
}

type random uint64

func (r *random) next() float64 {
	*r ^= *r << 13
	*r ^= *r >> 7
	*r ^= *r << 17
	return float64(*r>>11) / 9007199254740992.0
}

func maths(r *random) {
	const n, rounds = 4096, 50
	angles, xs, ys := make([]float64, n), make([]float64, n), make([]float64, n)
	for i := range angles {
		angles[i] = r.next()*12.0 - 6.0
		xs[i] = r.next()*100.0 + 0.5
		ys[i] = r.next()*100.0 - 50.0
	}
	measure("math.sin-cos", n*rounds, func() float64 {
		sum := 0.0
		for r := 0; r < rounds; r++ {
			for _, a := range angles {
				sum += math.Sin(a) + math.Cos(a)
			}
		}
		return sum
	})
	measure("math.atan2", n*rounds, func() float64 {
		sum := 0.0
		for r := 0; r < rounds; r++ {
			for i := range xs {
				sum += math.Atan2(ys[i], xs[i])
			}
		}
		return sum
	})
	measure("math.sqrt", n*rounds, func() float64 {
		sum := 0.0
		for r := 0; r < rounds; r++ {
			for _, x := range xs {
				sum += math.Sqrt(x)
			}
		}
		return sum
	})
	measure("math.rotate", n*rounds, func() float64 {
		sum := 0.0
		for r := 0; r < rounds; r++ {
			for i, a := range angles {
				s, c := math.Sin(a), math.Cos(a)
				sum += (xs[i]*c - ys[i]*s) * (xs[i]*s + ys[i]*c)
			}
		}
		return sum
	})
}

func fillAll[T uint8 | uint32 | float64](name string, items []T, size int, value func(int) T) {
	total := len(items) * size
	rounds := 1
	if total <= 1000000 {
		rounds = 20000000 / total
	}
	measure(fmt.Sprintf("fill.%s.%d.zero", name, total), total*rounds, func() float64 {
		sum := 0.0
		for r := 0; r < rounds; r++ {
			clear(items)
			sum += float64(items[r%len(items)])
		}
		return sum
	})
	measure(fmt.Sprintf("fill.%s.%d.changing", name, total), total*rounds, func() float64 {
		sum := 0.0
		for r := 0; r < rounds; r++ {
			x := value(r%100 + 1)
			for i := range items {
				items[i] = x
			}
			sum += float64(items[r%len(items)])
		}
		return sum
	})
}

func fill() {
	for _, total := range []int{15360, 1048576, 134217728} {
		fillAll("u8", make([]uint8, total), 1, func(n int) uint8 { return uint8(n) })
		fillAll("u32", make([]uint32, total/4), 4, func(n int) uint32 { return uint32(n) * 0x010203 })
		fillAll("f64", make([]float64, total/8), 8, func(n int) float64 { return float64(n) * 1.5 })
	}
}

type weapon struct {
	damage, cooldown int64
	spread, reach    float64
}

var weapons = [8]weapon{
	{9, 7, 0.5, 1.5}, {8, 12, 0.25, 20}, {24, 27, 0.75, 20}, {3, 2, 0.25, 20},
	{11, 12, 0.25, 20}, {40, 60, 0.25, 9}, {5, 12, 1.5, 20}, {100, 200, 0.25, 20},
}

func damage(i int) int64 { return weapons[i].damage + weapons[i].cooldown }

// Go has no defaults for fields. A function that fills them in is the usual way.
func newWeapon(damage int64) weapon {
	return weapon{damage: damage, cooldown: 12, spread: 0.25, reach: 20}
}

func tables(r *random) {
	const n, rounds = 4096, 200
	picks := make([]int, n)
	for i := range picks {
		picks[i] = int(r.next() * 8.0)
	}
	measure("tables.in-order", n*rounds, func() float64 {
		sum := int64(0)
		for r := 0; r < rounds; r++ {
			for i := 0; i < n; i++ {
				sum += damage((i + r) & 7)
			}
		}
		return float64(sum)
	})
	measure("tables.random", n*rounds, func() float64 {
		sum := int64(0)
		for r := 0; r < rounds; r++ {
			for _, pick := range picks {
				sum += damage(pick)
			}
		}
		return float64(sum)
	})
	made := make([]weapon, n)
	measure("tables.defaults", n*rounds, func() float64 {
		for r := 0; r < rounds; r++ {
			for i := range made {
				made[i] = newWeapon(int64(i + r))
			}
		}
		return float64(made[picks[0]].damage + made[n-1].cooldown)
	})
	measure("tables.explicit", n*rounds, func() float64 {
		for r := 0; r < rounds; r++ {
			for i := range made {
				made[i] = weapon{int64(i + r), 12, 0.25, 20}
			}
		}
		return float64(made[picks[0]].damage + made[n-1].cooldown)
	})
}

func clock() {
	measure("clock.read", 100000, func() float64 {
		var last time.Time
		for i := 0; i < 100000; i++ {
			last = time.Now()
		}
		if last.IsZero() {
			return 0
		}
		return 1
	})
	for _, wait := range []int{1, 5, 16} {
		var line strings.Builder
		for i := 0; i < min(1600/wait, 300); i++ {
			start := time.Now()
			time.Sleep(time.Duration(wait) * time.Millisecond)
			fmt.Fprintf(&line, " %d", time.Since(start).Nanoseconds()-int64(wait)*1000000)
		}
		fmt.Printf("clock.sleep-%d %d%s\n", wait, wait, line.String())
	}
	var line strings.Builder
	next := time.Now()
	for i := 0; i < 300; i++ {
		next = next.Add(5 * time.Millisecond)
		time.Sleep(time.Until(next))
		fmt.Fprintf(&line, " %d", time.Since(next).Nanoseconds())
	}
	fmt.Printf("clock.pace-5 5%s\n", line.String())
}

type voice struct {
	samples     []float32
	position    int
	left, right float32
}

func mix(voices []voice, block []float32) {
	clear(block)
	frames := len(block) / 2
	for v := range voices {
		voice := &voices[v]
		for done := 0; done < frames; {
			count := min(len(voice.samples)-voice.position, frames-done)
			from := voice.samples[voice.position : voice.position+count]
			to := block[done*2 : (done+count)*2]
			for i, x := range from {
				to[i*2] += float32(x * voice.left)
				to[i*2+1] += float32(x * voice.right)
			}
			done += count
			voice.position += count
			if voice.position == len(voice.samples) {
				voice.position = 0
			}
		}
	}
	for i, x := range block {
		if x > 1 {
			block[i] = 1
		} else if x < -1 {
			block[i] = -1
		}
	}
}

func audio() {
	for _, count := range []int{1, 8, 32} {
		for _, frames := range []int{128, 512} {
			voices := make([]voice, count)
			for v := range voices {
				samples := make([]float32, 48000+v*100)
				for i := range samples {
					samples[i] = float32(i*(v+3)%200-100) / 1600
				}
				volume, pan := 0.5+float64(v)/64, float64(v)/32-0.5
				left, right := 1.0, 1.0
				if pan > 0 {
					left = 1 - pan
				} else {
					right = 1 + pan
				}
				voices[v] = voice{samples, 0, float32(volume * left), float32(volume * right)}
			}
			block := make([]float32, frames*2)
			var line strings.Builder
			sum := int64(0)
			for i := 0; i < 6000; i++ {
				start := time.Now()
				mix(voices, block)
				took := time.Since(start).Nanoseconds()
				for _, x := range block {
					sum += int64(x * 32767)
				}
				if i >= 1000 {
					fmt.Fprintf(&line, " %d", took)
				}
			}
			fmt.Printf("audio.%d.%d %d%s\n", count, frames, sum, line.String())
		}
	}
}

func errors(path string) {
	text, err := os.ReadFile(path)
	if err != nil {
		panic(err)
	}
	one := map[string]func(float64) float64{"sin": math.Sin, "cos": math.Cos, "tan": math.Tan, "asin": math.Asin, "acos": math.Acos, "atan": math.Atan, "sqrt": math.Sqrt, "exp": math.Exp, "log": math.Log}
	two := map[string]func(float64, float64) float64{"atan2": math.Atan2, "pow": math.Pow, "hypot": math.Hypot}
	var names []string
	worst := map[string]float64{}
	for _, line := range strings.Split(strings.TrimSpace(string(text)), "\n") {
		parts := strings.Split(line, " ")
		x, _ := strconv.ParseFloat(parts[1], 64)
		y, _ := strconv.ParseFloat(parts[2], 64)
		want, _ := strconv.ParseFloat(parts[3], 64)
		var got float64
		if f := one[parts[0]]; f != nil {
			got = f(x)
		} else {
			got = two[parts[0]](x, y)
		}
		if _, known := worst[parts[0]]; !known {
			names = append(names, parts[0])
		}
		off := 0.0
		if got != want {
			off = math.Abs(got-want) / math.Max(math.Abs(want), 2.2250738585072014e-308) * 4503599627370496.0
		}
		worst[parts[0]] = math.Max(worst[parts[0]], off)
	}
	for _, name := range names {
		fmt.Printf("errors.%s 0 %v\n", name, worst[name])
	}
}

func main() {
	seed, _ := strconv.ParseUint(os.Args[2], 10, 64)
	r := random(seed)
	switch os.Args[1] {
	case "math":
		maths(&r)
	case "fill":
		fill()
	case "tables":
		tables(&r)
	case "clock":
		clock()
	case "audio":
		audio()
	default:
		errors(os.Args[3])
	}
}
