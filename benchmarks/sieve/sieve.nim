proc sieve(limit: int): int =
  var composite: seq[bool]
  for _ in 0 ..< limit: composite.add false
  for i in 2 ..< limit:
    if composite[i]: continue
    inc result
    for j in countup(i * i, limit - 1, i): composite[j] = true

proc main() =
  var total = 0
  for round in 0 ..< 20: total += sieve(5_000_000 + round)
  echo total

main()
