proc quicksort(xs: var seq[int], low, high: int) =
  if low >= high: return
  let pivot = xs[(low + high) div 2]
  var i = low
  var j = high
  while i <= j:
    while xs[i] < pivot: inc i
    while xs[j] > pivot: dec j
    if i <= j:
      swap(xs[i], xs[j])
      inc i
      dec j
  quicksort(xs, low, j)
  quicksort(xs, i, high)

proc main() =
  var xs: seq[int]
  var seed = 42
  for _ in 0 ..< 5_000_000:
    seed = seed * 16807 mod 2147483647
    xs.add seed
  quicksort(xs, 0, xs.high)
  var check = 0
  for i in countup(0, xs.high, 1000): check = (check * 31 + xs[i]) mod 1000000007
  echo check

main()
