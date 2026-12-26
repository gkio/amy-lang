proc longest(limit: int): int =
  var best = 0
  for i in 1 ..< limit:
    var n = i
    var steps = 0
    while n != 1:
      if n mod 2 == 0: n = n div 2
      else: n = 3 * n + 1
      inc steps
    if steps > best:
      best = steps
      result = i

echo longest(1_000_000)
