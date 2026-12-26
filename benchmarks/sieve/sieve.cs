int total = 0;
for (int round = 0; round < 20; round++) total += Sieve(5_000_000 + round);
Console.WriteLine(total);

static int Sieve(int limit)
{
    var composite = new List<bool>();
    for (int i = 0; i < limit; i++) composite.Add(false);
    int count = 0;
    for (int i = 2; i < limit; i++)
    {
        if (composite[i]) continue;
        count++;
        for (long j = (long)i * i; j < limit; j += i) composite[(int)j] = true;
    }
    return count;
}
