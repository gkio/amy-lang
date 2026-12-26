# Multiplies arrays of arrays, with the loops as they are usually written.
proc matrix(n: int, seed: int32): seq[seq[int32]] =
  var x = seed
  for _ in 0 ..< n:
    var row: seq[int32]
    for _ in 0 ..< n:
      # These wrap around.
      x = x *% 1103515245'i32 +% 12345'i32
      row.add(x shr 16 and 1023)
    result.add row

proc multiply(a, b: seq[seq[int32]], c: var seq[seq[int32]], n: int) =
  for i in 0 ..< n:
    for k in 0 ..< n:
      for j in 0 ..< n: c[i][j] += a[i][k] * b[k][j]

proc main() =
  const n = 512
  let a = matrix(n, 1)
  let b = matrix(n, 2)
  var c = newSeq[seq[int32]](n)
  for row in c.mitems: row = newSeq[int32](n)
  for _ in 0 ..< 4: multiply(a, b, c, n)
  var sum = 0
  for row in c:
    for x in row: sum += x
  echo sum

main()
