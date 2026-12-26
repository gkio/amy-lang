def longest(limit : Int64)
  best = at = 0_i64
  (1_i64...limit).each do |i|
    n = i
    steps = 0_i64
    while n != 1
      n = n.even? ? n // 2 : n * 3 + 1
      steps += 1
    end
    best, at = steps, i if steps > best
  end
  at
end

puts longest(1_000_000)
