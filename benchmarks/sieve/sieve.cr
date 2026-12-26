def sieve(limit)
  composite = [] of Bool
  limit.times { composite << false }
  count = 0
  (2...limit).each do |i|
    next if composite[i]
    count += 1
    # In 64 bits, since the square of a large number has no room in the usual 32.
    j = i.to_i64 * i
    while j < limit
      composite[j] = true
      j += i
    end
  end
  count
end

puts (0...20).sum { |round| sieve(5_000_000 + round) }
