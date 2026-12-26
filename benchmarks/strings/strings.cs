var words = new List<string>();
for (int i = 0; i < 3_000_000; i++) words.Add($"user-{i % 1000}:{i}");
long bytes = 0, matches = 0;
foreach (string word in words)
{
    bytes += word.Length;
    if (word.StartsWith("user-42", StringComparison.Ordinal)) matches++;
}
Console.WriteLine($"{bytes} {matches}");
