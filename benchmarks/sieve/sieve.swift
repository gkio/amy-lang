func sieve(_ limit: Int) -> Int {
  var composite: [Bool] = []
  composite.reserveCapacity(limit)
  for _ in 0..<limit { composite.append(false) }
  var count = 0
  for i in 2..<limit {
    if composite[i] { continue }
    count += 1
    var j = i * i
    while j < limit { composite[j] = true; j += i }
  }
  return count
}
var total = 0
for round in 0..<20 { total += sieve(5_000_000 + round) }
print(total)
