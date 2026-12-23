// Multiplies arrays of arrays, with the loops as they are usually written.
func matrix(_ n: Int, _ seed: Int32) -> [[Int32]] {
    var x = seed
    var rows: [[Int32]] = []
    for _ in 0..<n {
        var row: [Int32] = []
        for _ in 0..<n {
            x = x &* 1103515245 &+ 12345
            row.append(x >> 16 & 1023)
        }
        rows.append(row)
    }
    return rows
}

func multiply(_ a: [[Int32]], _ b: [[Int32]], _ c: inout [[Int32]], _ n: Int) {
    for i in 0..<n { for k in 0..<n { for j in 0..<n { c[i][j] += a[i][k] * b[k][j] } } }
}

let n = 512
let a = matrix(n, 1), b = matrix(n, 2)
var c = [[Int32]](repeating: [Int32](repeating: 0, count: n), count: n)
for _ in 0..<4 { multiply(a, b, &c, n) }
var sum: Int64 = 0
for row in c { for x in row { sum += Int64(x) } }
print(sum)
