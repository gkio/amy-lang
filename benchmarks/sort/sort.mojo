def quicksort(mut xs: List[Int], low: Int, high: Int):
    if low >= high:
        return
    var pivot = xs[(low + high) // 2]
    var i = low
    var j = high
    while i <= j:
        while xs[i] < pivot:
            i += 1
        while xs[j] > pivot:
            j -= 1
        if i <= j:
            var x = xs[i]
            xs[i] = xs[j]
            xs[j] = x
            i += 1
            j -= 1
    quicksort(xs, low, j)
    quicksort(xs, i, high)

def main():
    var xs = List[Int]()
    var seed = 42
    for _ in range(5000000):
        seed = seed * 16807 % 2147483647
        xs.append(seed)
    quicksort(xs, 0, len(xs) - 1)
    var check = 0
    for i in range(0, len(xs), 1000):
        check = (check * 31 + xs[i]) % 1000000007
    print(check)
