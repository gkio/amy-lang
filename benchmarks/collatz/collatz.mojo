def longest(limit: Int) -> Int:
    var best = 0
    var at = 0
    for i in range(1, limit):
        var n = i
        var steps = 0
        while n != 1:
            n = n // 2 if n % 2 == 0 else 3 * n + 1
            steps += 1
        if steps > best:
            best = steps
            at = i
    return at

def main():
    print(longest(1000000), end="")
