def sieve(limit: Int) -> Int:
    var composite = List[Bool](capacity=limit)
    for _ in range(limit):
        composite.append(False)
    var count = 0
    for i in range(2, limit):
        if composite[i]:
            continue
        count += 1
        var j = i * i
        while j < limit:
            composite[j] = True
            j += i
    return count

def main():
    var total = 0
    for round in range(20):
        total += sieve(5000000 + round)
    print(total)
