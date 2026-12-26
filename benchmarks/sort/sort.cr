def quicksort(xs : Array(Int64), low : Int32, high : Int32)
  return if low >= high
  pivot = xs[(low + high) // 2]
  i, j = low, high
  while i <= j
    while xs[i] < pivot
      i += 1
    end
    while xs[j] > pivot
      j -= 1
    end
    if i <= j
      xs.swap(i, j)
      i += 1
      j -= 1
    end
  end
  quicksort(xs, low, j)
  quicksort(xs, i, high)
end

xs = [] of Int64
seed = 42_i64
5_000_000.times do
  seed = seed * 16807 % 2147483647
  xs << seed
end
quicksort(xs, 0, xs.size - 1)
check = 0_i64
0.step(to: xs.size, by: 1000, exclusive: true) { |i| check = (check * 31 + xs[i]) % 1000000007 }
puts check
