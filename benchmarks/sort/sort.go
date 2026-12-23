package main

import "fmt"

func quicksort(xs []int64, low, high int) {
	if low >= high {
		return
	}
	pivot := xs[(low+high)/2]
	i, j := low, high
	for i <= j {
		for xs[i] < pivot {
			i++
		}
		for xs[j] > pivot {
			j--
		}
		if i <= j {
			xs[i], xs[j] = xs[j], xs[i]
			i++
			j--
		}
	}
	quicksort(xs, low, j)
	quicksort(xs, i, high)
}
func main() {
	var xs []int64
	seed := int64(42)
	for i := 0; i < 5000000; i++ {
		seed = seed * 16807 % 2147483647
		xs = append(xs, seed)
	}
	quicksort(xs, 0, len(xs)-1)
	check := int64(0)
	for i := 0; i < len(xs); i += 1000 {
		check = (check*31 + xs[i]) % 1000000007
	}
	fmt.Println(check)
}
