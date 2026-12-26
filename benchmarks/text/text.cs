string text = File.ReadAllText(args[0]);

long found = 0;
for (int at = text.IndexOf("the", StringComparison.Ordinal); at >= 0; at = text.IndexOf("the", at + 1, StringComparison.Ordinal)) found++;
Console.WriteLine(found);

Console.WriteLine(text.Replace("an", "the").Length);

string[] words = text[..20_000_000].Split(' ');
int longest = 0;
foreach (string word in words) longest = Math.Max(longest, word.Length);
Console.WriteLine(words.Length);
Console.WriteLine(longest);
