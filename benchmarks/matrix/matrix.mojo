# Multiplies arrays of arrays, with the loops as they are usually written.
def matrix(n: Int, seed: Int32) -> List[List[Int32]]:
    var x = seed
    var rows = List[List[Int32]]()
    for _ in range(n):
        var row = List[Int32]()
        for _ in range(n):
            x = x * 1103515245 + 12345
            row.append(x >> 16 & 1023)
        rows.append(row^)
    return rows^

def multiply(a: List[List[Int32]], b: List[List[Int32]], mut c: List[List[Int32]], n: Int):
    for i in range(n):
        for k in range(n):
            for j in range(n):
                c[i][j] += a[i][k] * b[k][j]

def main():
    var n = 512
    var a = matrix(n, 1)
    var b = matrix(n, 2)
    var c = List[List[Int32]]()
    for _ in range(n):
        var row = List[Int32]()
        for _ in range(n):
            row.append(0)
        c.append(row^)
    for _ in range(4):
        multiply(a, b, c, n)
    var sum: Int64 = 0
    for i in range(n):
        for j in range(n):
            sum += Int64(c[i][j])
    print(sum)
