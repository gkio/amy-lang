func run() {
  var words: [String] = []
  for i in 0..<3_000_000 { words.append("user-\(i % 1000):\(i)") }
  var bytes = 0, matches = 0
  for word in words {
    bytes += word.utf8.count
    if word.hasPrefix("user-42") { matches += 1 }
  }
  print(bytes, matches)
}
run()
