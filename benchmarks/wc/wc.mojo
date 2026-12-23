from std.sys import argv

def main() raises:
    var path = String(argv()[1])
    var text: List[UInt8]
    with open(path, "r") as file:
        text = file.read_bytes()
    var lines = 0
    var words = 0
    var in_word = False
    for byte in text:
        if byte == 10:
            lines += 1
        var space = byte == 32 or (byte >= 9 and byte <= 13)
        if in_word and space:
            words += 1
        in_word = not space
    if in_word:
        words += 1
    print(lines, words, len(text), path)
