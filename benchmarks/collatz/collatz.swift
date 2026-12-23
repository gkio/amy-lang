func longest(_ limit: Int) -> Int {
  var best = 0, at = 0, i = 1
  while i < limit {
    var n = i, steps = 0
    while n != 1 { n = n % 2 == 0 ? n / 2 : 3 * n + 1; steps += 1 }
    if steps > best { best = steps; at = i }
    i += 1
  }
  return at
}
print(longest(1_000_000), terminator: "")
