func quicksort(_ xs: inout [Int], _ low: Int, _ high: Int) {
  if low >= high { return }
  let pivot = xs[(low + high) / 2]
  var i = low, j = high
  while i <= j {
    while xs[i] < pivot { i += 1 }
    while xs[j] > pivot { j -= 1 }
    if i <= j { xs.swapAt(i, j); i += 1; j -= 1 }
  }
  quicksort(&xs, low, j)
  quicksort(&xs, i, high)
}
func run() {
  var xs: [Int] = []
  var seed = 42
  for _ in 0..<5_000_000 { seed = seed * 16807 % 2147483647; xs.append(seed) }
  quicksort(&xs, 0, xs.count - 1)
  var check = 0
  for i in stride(from: 0, to: xs.count, by: 1000) { check = (check * 31 + xs[i]) % 1_000_000_007 }
  print(check)
}
run()
