var xs = new List<long>();
long seed = 42;
for (int i = 0; i < 5_000_000; i++)
{
    seed = seed * 16807 % 2147483647;
    xs.Add(seed);
}
Quicksort(xs, 0, xs.Count - 1);
long check = 0;
for (int i = 0; i < xs.Count; i += 1000) check = (check * 31 + xs[i]) % 1000000007;
Console.WriteLine(check);

static void Quicksort(List<long> xs, int low, int high)
{
    if (low >= high) return;
    long pivot = xs[(low + high) / 2];
    int i = low, j = high;
    while (i <= j)
    {
        while (xs[i] < pivot) i++;
        while (xs[j] > pivot) j--;
        if (i <= j)
        {
            (xs[i], xs[j]) = (xs[j], xs[i]);
            i++;
            j--;
        }
    }
    Quicksort(xs, low, j);
    Quicksort(xs, i, high);
}
