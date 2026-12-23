// The replay of examples/dungeon.amy, function by function. It has to print the same. Go may compute `x*y + z` with one
// rounding, also across statements, instead of two, which gives other results. `float64(x*y)` keeps it from doing that.
package main

import (
	"fmt"
	"math"
	"os"
	"slices"
	"strconv"
	"time"
)

const (
	stab = iota
	shot
	blast
	hurt
	death
)

type weapon struct {
	name             string
	damage, cooldown int
	spread, reach    float64
	effect           int
}

var weapons = [3]weapon{{"knife", 9, 7, 0.5, 1.4, stab}, {"pistol", 8, 12, 0.12, 20, shot}, {"shotgun", 24, 27, 0.3, 20, blast}}

type kind struct {
	sign          byte
	health        int
	speed         float64
	damage, pause int
	color         uint8
	art           [8]string
}

var kinds = [3]kind{
	{'b', 8, 0.09, 2, 15, 141, [8]string{"#      #", "##    ##", "### ####", "########", " ##oo## ", "  ####  ", "   ##   ", "        "}},
	{'i', 20, 0.045, 4, 24, 160, [8]string{" #    # ", " ###### ", " #o##o# ", " ###### ", "# #### #", "########", "  ####  ", " ##  ## "}},
	{'o', 60, 0.03, 11, 36, 71, [8]string{"  ####  ", " #o##o# ", " ###### ", "##=##=##", "########", "########", " ###### ", " ##  ## "}},
}

var level = [16]string{
	"########################",
	"#@....i#.......#...i...#",
	"#......#..b....#.......#",
	"#...%..#.......%.......#",
	"#...%......%...........#",
	"#...%.b#...%...%..o....#",
	"#......#.......#.......#",
	"####.###..i....####.####",
	"#..............b.......#",
	"#..b...%%%%............#",
	"#......%..%.....%%.....#",
	"#......%.......%%....i.#",
	"#..i...%..%........b...#",
	"#......%%%%...o........#",
	"#......................#",
	"########################",
}

type monster struct {
	kind               int
	x, y               float64
	health, wait, hurt int
}

type wish struct {
	from, ahead, turn int
	fire              bool
	weapon            int
}

const turns = 512
const grid = 65536.0

type world struct {
	x, y                            float64
	facing                          int
	health, score, weapon, cooldown int
	fired, struck                   int
	monsters                        []monster
	effects                         []int
	sines                           []float64
	random                          uint32
}

func newWorld(seed uint32) *world {
	w := &world{health: 100, weapon: 1, fired: 99, struck: 99, random: seed*2 + 1}
	for i := 0; i < turns; i++ {
		w.sines = append(w.sines, math.Round(float64(math.Sin(float64(float64(i)/turns*2.0)*math.Pi)*1e9))/1e9)
	}
	for row, line := range level {
		for column := 0; column < len(line); column++ {
			x, y, sign := float64(column)+0.5, float64(row)+0.5, line[column]
			if sign == '@' {
				w.x, w.y = x, y
			}
			for k := range kinds {
				if kinds[k].sign == sign {
					w.monsters = append(w.monsters, monster{kind: k, x: x, y: y, health: kinds[k].health})
				}
			}
		}
	}
	return w
}

func (w *world) ahead() float64 { return w.sines[(w.facing+turns/4)%turns] }
func (w *world) aside() float64 { return w.sines[w.facing] }
func (w *world) over() bool     { return w.health <= 0 || len(w.monsters) == 0 }

func (w *world) step(want *wish) {
	w.effects = w.effects[:0]
	if w.cooldown > 0 {
		w.cooldown--
	}
	w.fired++
	w.struck++
	w.facing = (w.facing + want.turn*5 + turns) % turns
	pace := float64(want.ahead) * 0.11
	w.walk(pace*w.ahead(), pace*w.aside())
	if want.weapon >= 0 && want.weapon < len(weapons) {
		w.weapon = want.weapon
	}
	if want.fire && w.cooldown == 0 {
		w.fire()
	}
	for i := range w.monsters {
		w.move(&w.monsters[i])
	}
}

func (w *world) walk(dx, dy float64) {
	if !isWall(w.x+float64(dx*2.5), w.y) {
		w.x = onGrid(w.x + float64(dx))
	}
	if !isWall(w.x, w.y+float64(dy*2.5)) {
		w.y = onGrid(w.y + float64(dy))
	}
}

func (w *world) fire() {
	weapon := &weapons[w.weapon]
	w.cooldown = weapon.cooldown
	w.fired = 0
	w.effects = append(w.effects, weapon.effect)
	nearest, target := weapon.reach, -1
	for i := range w.monsters {
		dx, dy := w.monsters[i].x-w.x, w.monsters[i].y-w.y
		depth := float64(dx*w.ahead()) + float64(dy*w.aside())
		side := math.Abs(float64(dy*w.ahead()) - float64(dx*w.aside()))
		if depth > 0 && depth < nearest && side < 0.3+float64(depth*weapon.spread*0.5) && w.sees(dx, dy) {
			nearest, target = depth, i
		}
	}
	if target < 0 {
		return
	}
	m := &w.monsters[target]
	m.hurt = 4
	m.health -= weapon.damage + w.chance(5)
	if m.health > 0 {
		return
	}
	w.effects = append(w.effects, death)
	w.score += kinds[m.kind].health
	*m = w.monsters[len(w.monsters)-1]
	w.monsters = w.monsters[:len(w.monsters)-1]
}

func (w *world) move(m *monster) {
	kind := &kinds[m.kind]
	if m.wait > 0 {
		m.wait--
	}
	if m.hurt > 0 {
		m.hurt--
	}
	dx, dy := w.x-m.x, w.y-m.y
	distance := math.Hypot(dx, dy)
	if distance > 9 || !w.sees(-dx, -dy) {
		return
	}
	if distance > 0.9 {
		x := onGrid(m.x + float64(dx/distance*kind.speed))
		y := onGrid(m.y + float64(dy/distance*kind.speed))
		if !isWall(x, m.y) {
			m.x = x
		}
		if !isWall(m.x, y) {
			m.y = y
		}
	} else if m.wait == 0 {
		m.wait = kind.pause
		w.health -= kind.damage + w.chance(3)
		w.struck = 0
		w.effects = append(w.effects, hurt)
	}
}

func (w *world) sees(dx, dy float64) bool {
	steps := math.Floor(math.Hypot(dx, dy) * 4)
	for i := 1.0; i < steps; i++ {
		if isWall(w.x+float64(dx*i/steps), w.y+float64(dy*i/steps)) {
			return false
		}
	}
	return true
}

func (w *world) chance(limit int) int {
	w.random = scramble(w.random)
	return int(w.random>>1) % limit
}

func scramble(x uint32) uint32 {
	a := x ^ x<<13
	b := a ^ a>>17
	return b ^ b<<5
}

func onGrid(x float64) float64 { return math.Round(x*grid) / grid }

func tile(column, row int) byte {
	if row < 0 || row >= len(level) || column < 0 || column >= len(level[0]) {
		return '#'
	}
	return level[row][column]
}

func isWall(x, y float64) bool {
	sign := tile(int(math.Floor(x)), int(math.Floor(y)))
	return sign == '#' || sign == '%'
}

const wide = 0.66
const high = 0.38

var gun = [4]string{"  __  ", " |  | ", " |  | ", "/|  |\\"}
var browns = [6]int{137, 131, 95, 94, 58, 52}

type seen struct {
	monster     int
	depth, side float64
}

type screen struct {
	columns, rows       int
	signs, inks, papers []uint8
	depth               []float64
}

func newScreen(columns, rows int) *screen {
	n := columns * rows
	return &screen{columns, rows, make([]uint8, n), make([]uint8, n), make([]uint8, n), make([]float64, columns)}
}

func fill[T any](items []T, x T) {
	for i := range items {
		items[i] = x
	}
}

func (s *screen) draw(w *world) {
	fill(s.signs, ' ')
	fill(s.inks, 15)
	fill(s.papers, 235)
	fill(s.papers[:s.columns*(s.rows/2)], 17)
	fill(s.depth, 1000)
	for column := range s.depth {
		s.wall(w, column)
	}
	s.monsters(w)
	s.status(w)
}

func (s *screen) wall(w *world, column int) {
	across := (float64(2*float64(column)/float64(s.columns)) - 1) * wide
	dx := w.ahead() - float64(w.aside()*across)
	dy := w.aside() + float64(w.ahead()*across)
	stepX, stepY := 1e30, 1e30
	if dx != 0 {
		stepX = math.Abs(1 / dx)
	}
	if dy != 0 {
		stepY = math.Abs(1 / dy)
	}
	x, y := int(math.Floor(w.x)), int(math.Floor(w.y))
	nextX, nextY, turnX, turnY := float64((float64(x)+1-w.x)*stepX), float64((float64(y)+1-w.y)*stepY), 1, 1
	if dx < 0 {
		nextX, turnX = float64((w.x-float64(x))*stepX), -1
	}
	if dy < 0 {
		nextY, turnY = float64((w.y-float64(y))*stepY), -1
	}
	distance, side := 0.0, 0
	sign := tile(x, y)
	for sign != '#' && sign != '%' {
		if nextX < nextY {
			distance = nextX
			nextX += stepX
			x += turnX
			side = 0
		} else {
			distance = nextY
			nextY += stepY
			y += turnY
			side = 2
		}
		sign = tile(x, y)
	}
	distance = max(distance, 0.05)
	s.depth[column] = distance
	half := min(float64(s.columns)*high/distance, float64(s.rows)) / 2
	middle := float64(s.rows) / 2
	top := int(max(math.Floor(middle-half), 0))
	bottom := int(min(math.Floor(middle+half), float64(s.rows)))
	var paper uint8
	if sign == '#' {
		paper = uint8(252 - int(min(distance*1.6, 14)) - side)
	} else {
		paper = uint8(browns[int(min(distance/2.5, 4))+side/2])
	}
	for row := top; row < bottom; row++ {
		s.papers[row*s.columns+column] = paper
	}
}

func (s *screen) monsters(w *world) {
	var order []seen
	for i := range w.monsters {
		dx, dy := w.monsters[i].x-w.x, w.monsters[i].y-w.y
		depth := float64(dx*w.ahead()) + float64(dy*w.aside())
		if depth > 0.3 {
			order = append(order, seen{i, depth, (float64(dy*w.ahead()) - float64(dx*w.aside())) / depth})
		}
	}
	slices.SortStableFunc(order, func(a, b seen) int {
		if a.depth < b.depth {
			return 1
		} else if a.depth > b.depth {
			return -1
		}
		return 0
	})
	columns, rows := float64(s.columns), float64(s.rows)
	for _, one := range order {
		m := &w.monsters[one.monster]
		kind := &kinds[m.kind]
		tall := float64(columns * high / one.depth * 0.8)
		broad := float64(tall * 2)
		left := float64((one.side/wide+1)*columns/2) - broad/2
		top := rows/2 + float64(columns*high/one.depth/2) - tall
		for column := int(max(math.Floor(left), 0)); column < s.columns && float64(column) < left+broad; column++ {
			if s.depth[column] <= one.depth || float64(column) < left {
				continue
			}
			at := int((float64(column) - left) / broad * 8)
			for row := int(max(math.Floor(top), 0)); row < s.rows && float64(row) < top+tall; row++ {
				if float64(row) < top {
					continue
				}
				sign := kind.art[int((float64(row)-top)/tall*8)][at]
				if sign == ' ' {
					continue
				}
				paper := uint8(226)
				if m.hurt > 0 {
					paper = 231
				} else if sign == '#' {
					paper = kind.color
				}
				s.papers[row*s.columns+column] = paper
			}
		}
	}
}

func (s *screen) status(w *world) {
	middle, kick := s.columns/2, 0
	if w.fired < 3 {
		kick = 1
	}
	for i, line := range gun {
		s.text(middle-3, s.rows-1-len(gun)+i+kick, line, 250)
	}
	if w.fired < 2 && w.weapon > 0 {
		s.text(middle-2, s.rows-2-len(gun), "\\**/", 226)
	}
	s.text(middle, s.rows/2, "+", 15)
	last := (s.rows - 1) * s.columns
	paper := uint8(236)
	if w.struck < 4 {
		paper = 124
	}
	fill(s.signs[last:], ' ')
	fill(s.papers[last:], paper)
	s.text(1, s.rows-1, fmt.Sprintf("health %d   %s   score %d   %d left", max(w.health, 0), weapons[w.weapon].name, w.score, len(w.monsters)), 15)
}

func (s *screen) text(column, row int, text string, ink uint8) {
	if row < 0 || row >= s.rows {
		return
	}
	for i := 0; i < len(text); i++ {
		at := column + i
		if at < 0 || at >= s.columns || text[i] == ' ' {
			continue
		}
		s.signs[row*s.columns+at] = text[i]
		s.inks[row*s.columns+at] = ink
	}
}

func (s *screen) show(out []byte) []byte {
	ink, paper := 256, 256
	for row := 0; row < s.rows; row++ {
		out = append(out, "\x1b["...)
		out = strconv.AppendInt(out, int64(row+1), 10)
		out = append(out, ";1H"...)
		for i := row * s.columns; i < (row+1)*s.columns; i++ {
			if int(s.papers[i]) != paper {
				paper = int(s.papers[i])
				out = append(out, "\x1b[48;5;"...)
				out = strconv.AppendInt(out, int64(paper), 10)
				out = append(out, 'm')
			}
			if s.signs[i] != ' ' && int(s.inks[i]) != ink {
				ink = int(s.inks[i])
				out = append(out, "\x1b[38;5;"...)
				out = strconv.AppendInt(out, int64(ink), 10)
				out = append(out, 'm')
			}
			out = append(out, s.signs[i])
		}
	}
	return out
}

func (s *screen) checksum(sum uint32) uint32 {
	for _, plane := range [][]uint8{s.signs, s.inks, s.papers} {
		for _, x := range plane {
			sum = (sum ^ uint32(x)) * 16777619
		}
	}
	return sum
}

const rate = 48000

type recipe struct{ seconds, from, to, noise, volume float64 }

var recipes = [5]recipe{{0.09, 900, 300, 0.6, 0.25}, {0.22, 420, 60, 0.7, 0.5}, {0.5, 180, 30, 0.85, 0.8}, {0.25, 200, 90, 0.15, 0.5}, {0.6, 500, 40, 0.3, 0.6}}
var notes = [8]float64{55, 55, 65.406, 55, 73.416, 65.406, 49, 51.913}

func makeSound(r recipe) []float32 {
	samples := make([]float32, int(r.seconds*rate))
	turn, random := 0.0, uint32(2463534242)
	for i := range samples {
		at := float64(i) / float64(len(samples))
		turn += (r.from + float64((r.to-r.from)*at)) / rate
		random = scramble(random)
		hiss := float64(random>>8)/8388608 - 1
		tone := math.Sin(float64(turn*2) * math.Pi)
		samples[i] = float32((float64(tone*(1-r.noise)) + float64(hiss*r.noise)) * math.Exp(at*-5) * r.volume)
	}
	return samples
}

func music() []float32 {
	length := rate / 3
	samples := make([]float32, 0, length*len(notes))
	for _, note := range notes {
		for i := 0; i < length; i++ {
			time := float64(i) / rate
			wave := math.Sin(float64(time*note*2)*math.Pi) + float64(0.4*math.Sin(float64(time*note*4)*math.Pi))
			samples = append(samples, float32(wave*math.Exp(time*-6)*0.5))
		}
	}
	return samples
}

type voice struct {
	number, sound, position int
	left, right             float32
	again                   bool
}

type audio struct {
	sounds        [][]float32
	voices        [32]voice
	played, mixed int
}

func (a *audio) play(sound int, volume, pan float64, again bool) {
	a.played++
	best := -1
	for i := range a.voices {
		if a.voices[i].number == 0 {
			best = i
			break
		}
		if !a.voices[i].again && (best < 0 || a.voices[i].number < a.voices[best].number) {
			best = i
		}
	}
	if best < 0 {
		return
	}
	left, right := 1.0, 1.0
	if pan > 0 {
		left = 1 - pan
	} else {
		right = 1 + pan
	}
	a.voices[best] = voice{a.played, sound, 0, float32(volume * left), float32(volume * right), again}
}

func (a *audio) mix(block []float32) {
	clear(block)
	frames := len(block) / 2
	for v := range a.voices {
		voice := &a.voices[v]
		if voice.number == 0 {
			continue
		}
		samples := a.sounds[voice.sound]
		for done := 0; done < frames; {
			count := min(len(samples)-voice.position, frames-done)
			to := block[done*2 : (done+count)*2]
			for i, x := range samples[voice.position : voice.position+count] {
				to[i*2] += float32(x * voice.left)
				to[i*2+1] += float32(x * voice.right)
			}
			done += count
			voice.position += count
			if voice.position < len(samples) {
				break
			}
			if !voice.again {
				voice.number = 0
				break
			}
			voice.position = 0
		}
	}
	for i, x := range block {
		if x > 1 {
			block[i] = 1
		} else if x < -1 {
			block[i] = -1
		}
	}
	a.mixed += frames
}

var script = [20]wish{
	{0, 0, 0, false, 2}, {1, 0, 0, true, -1}, {75, 1, 0, false, -1}, {133, 0, 1, true, -1},
	{148, 1, 0, false, -1}, {186, 1, 0, true, -1}, {243, -1, 0, true, 0}, {285, 0, 0, true, -1},
	{322, 0, 0, true, 1}, {370, 0, 0, true, -1}, {419, 1, 1, true, -1}, {439, 1, 0, true, -1},
	{464, -1, -1, true, -1}, {470, 0, 1, false, -1}, {483, -1, 0, true, -1}, {491, 1, -1, false, -1},
	{501, 1, 1, false, -1}, {513, 1, -1, true, 2}, {531, -1, 0, true, -1}, {554, 0, 0, true, -1},
}

const loop = 600

func main() {
	steps, _ := strconv.Atoi(os.Args[1])
	a := audio{sounds: [][]float32{music()}}
	for _, r := range recipes {
		a.sounds = append(a.sounds, makeSound(r))
	}
	a.play(0, 0.35, 0, true)
	w := newWorld(1)
	s := newScreen(80, 24)
	var frame []byte
	block := make([]float32, rate/30*2)
	saw := uint32(2166136261)
	heard := saw
	bytes, games, score, at := 0, 1, 0, 0
	times := make([]int64, 0, steps)
	for step := 0; step < steps; step++ {
		start := time.Now()
		if step%loop == 0 {
			at = 0
		}
		if w.over() || step > 0 && step%loop == 0 {
			games++
			score += w.score
			w = newWorld(uint32(games))
		}
		if at+1 < len(script) && script[at+1].from <= step%loop {
			at++
		}
		w.step(&script[at])
		for _, effect := range w.effects {
			pan := 0.0
			if effect == hurt {
				pan = -0.4
			}
			a.play(effect+1, 0.7, pan, false)
		}
		a.mix(block)
		s.draw(w)
		frame = s.show(frame[:0])
		bytes += len(frame)
		saw = s.checksum(saw)
		for _, sample := range block {
			heard = (heard ^ uint32(int16(sample*32767))) * 16777619
		}
		times = append(times, time.Since(start).Nanoseconds())
	}
	score += w.score
	fmt.Printf("%d steps, %d games, %d frames of sound, %d bytes drawn\n", steps, games, a.mixed, bytes)
	fmt.Printf("score %d, health %d, %d monsters left\n", score, w.health, len(w.monsters))
	fmt.Printf("seen %d, heard %d\n", saw, heard)
	slices.Sort(times)
	fmt.Fprintf(os.Stderr, "half of the steps took under %d µs, 99%% under %d µs, all under %d µs\n", times[steps/2]/1000, times[steps*99/100]/1000, times[steps-1]/1000+1)
}
