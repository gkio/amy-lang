package main

import "fmt"

type Expr interface{ evaluate() int64 }
type Num struct{ value int64 }
type Add struct{ left, right Expr }
type Mul struct{ left, right Expr }

func (e *Num) evaluate() int64 { return e.value }
func (e *Add) evaluate() int64 { return (e.left.evaluate() + e.right.evaluate()) % 1000003 }
func (e *Mul) evaluate() int64 { return e.left.evaluate() * e.right.evaluate() % 1000003 }

func build(depth, n int64) Expr {
	if depth == 0 {
		return &Num{n % 7}
	}
	left := build(depth-1, n*2+1)
	right := build(depth-1, n*3+2)
	if n%2 == 0 {
		return &Add{left, right}
	}
	return &Mul{left, right}
}

func main() {
	sum := int64(0)
	for i := int64(0); i < 20; i++ {
		sum += build(18, i).evaluate()
	}
	fmt.Println(sum)
}
