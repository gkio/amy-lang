byte[] text = File.ReadAllBytes(args[0]);
long lines = 0, words = 0;
bool inWord = false;
foreach (byte b in text)
{
    if (b == '\n') lines++;
    bool space = b == ' ' || (b >= 9 && b <= 13);
    if (inWord && space) words++;
    inWord = !space;
}
if (inWord) words++;
Console.WriteLine($"{lines} {words} {text.Length} {args[0]}");
