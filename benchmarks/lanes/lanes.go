package main

import ("fmt"; "os"; "strings")

func dotPlain(a, b []float64) float64 { s := 0.0; for i := range a { s += float64(a[i] * b[i]) }; return s }
func dotLanes(a, b []float64) float64 {
	var s [8]float64
	for i := 0; i+8 <= len(a); i += 8 {
		x, y := a[i:i+8], b[i:i+8]
		for k := 0; k < 8; k++ { s[k] += float64(x[k] * y[k]) }
	}
	return s[0] + s[1] + s[2] + s[3] + s[4] + s[5] + s[6] + s[7]
}
func sumPlain(a []float32) float32 { var s float32; for _, x := range a { s += x }; return s }
func sumLanes(a []float32) float32 {
	var s [16]float32
	for i := 0; i+16 <= len(a); i += 16 { x := a[i:i+16]; for k := 0; k < 16; k++ { s[k] += x[k] } }
	all := s[0]
	for k := 1; k < 16; k++ { all += s[k] }
	return all
}
func findPlain(a []byte, x byte) int { for i := range a { if a[i] == x { return i } }; return -1 }
func findLanes(a []byte, x byte) int {
	for i := 0; i+64 <= len(a); i += 64 {
		part := a[i:i+64]
		var hit byte
		for k := 0; k < 64; k++ { var one byte; if part[k] == x { one = 1 }; hit |= one }
		if hit != 0 { for k := 0; k < 64; k++ { if part[k] == x { return i + k } } }
	}
	return -1
}
func mandelPlain(cr, ci float64) int {
	zr, zi, n := 0.0, 0.0, 0
	for n < 100 && zr*zr+zi*zi <= 4.0 { r := zr*zr - zi*zi + cr; ri := zr * zi; zi = ri + ri + ci; zr = r; n++ }
	return n
}
func mandelLanes(x, dx, ci float64) int {
	var cr, zr, zi [4]float64
	var count, inside [4]int
	for k := 0; k < 4; k++ { cr[k] = x + dx*float64(k); inside[k] = 1 }
	for n := 0; n < 100; n++ {
		any := 0
		for k := 0; k < 4; k++ {
			rr, ii := zr[k]*zr[k], zi[k]*zi[k]
			if !(rr+ii <= 4.0) { inside[k] = 0 }
			ri := zr[k] * zi[k]
			zi[k] = ri + ri + ci
			zr[k] = rr - ii + cr[k]
			count[k] += inside[k]
			any |= inside[k]
		}
		if any == 0 { break }
	}
	return count[0] + count[1] + count[2] + count[3]
}
func main() {
	how := os.Args[1]
	var a, b []float64
	var f []float32
	var bytes []byte
	seed := 1
	for i := 0; i < 1024; i++ { seed = (seed*1103515245 + 12345) % 2147483648; a = append(a, float64(seed)/2147483648.0); b = append(b, float64(seed%1000)/7.0) }
	for i := 0; i < 4096; i++ { seed = (seed*1103515245 + 12345) % 2147483648; f = append(f, float32(seed%1000)/3.0) }
	for i := 0; i < 65536; i++ { bytes = append(bytes, byte(i%200)) }
	bytes[65500] = 255
	if strings.HasPrefix(how, "dot") {
		total := 0.0
		for round := 0; round < 300000; round++ { a[round%1024] += 0.5; if how == "dot.plain" { total += dotPlain(a, b) } else { total += dotLanes(a, b) } }
		fmt.Printf("%.4f\n", total)
	}
	if strings.HasPrefix(how, "sum") {
		total := 0.0
		for round := 0; round < 100000; round++ { f[round%4096] += 0.5; if how == "sum.plain" { total += float64(sumPlain(f)) } else { total += float64(sumLanes(f)) } }
		fmt.Printf("%.4f\n", total)
	}
	if strings.HasPrefix(how, "find") {
		total := 0
		for round := 0; round < 10000; round++ { bytes[round] = byte(round % 100); if how == "find.plain" { total += findPlain(bytes, 255) } else { total += findLanes(bytes, 255) } }
		fmt.Println(total)
	}
	if strings.HasPrefix(how, "mandel") {
		total := 0
		dx := 3.0 / 1200.0
		for row := 0; row < 800; row++ {
			y := float64(row)*(2.0/800.0) - 1.0
			for column := 0; column < 1200; column += 4 {
				x := float64(column)*dx - 2.0
				if how == "mandel.plain" { for k := 0; k < 4; k++ { total += mandelPlain(x+dx*float64(k), y) } } else { total += mandelLanes(x, dx, y) }
			}
		}
		fmt.Println(total)
	}
}
