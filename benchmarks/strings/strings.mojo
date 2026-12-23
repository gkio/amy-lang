def main():
    var words = List[String]()
    for i in range(3000000):
        words.append(String("user-", i % 1000, ":", i))
    var bytes = 0
    var matches = 0
    for word in words:
        bytes += word.byte_length()
        if word.startswith("user-42"):
            matches += 1
    print(bytes, matches)
