from std.sys import argv

def main() raises:
    var text: String
    with open(String(argv()[1]), "r") as file:
        text = file.read()
    var found = 0
    var at = text.find("the")
    while at:
        found += 1
        at = text.find("the", at.value() + 1)
    print(found)
    print(text.replace("an", "the").byte_length())
    var words = List[String]()
    for part in text[byte=0:20000000].split(" "):
        words.append(String(part))
    var longest = 0
    for word in words:
        longest = max(longest, word.byte_length())
    print(len(words))
    print(longest)
