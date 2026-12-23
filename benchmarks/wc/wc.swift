import Foundation
func count(_ text: [UInt8]) -> (Int, Int, Int) {
  var lines = 0, words = 0, inWord = false
  for byte in text {
    if byte == 10 { lines += 1 }
    let space = byte == 32 || (byte >= 9 && byte <= 13)
    if inWord && space { words += 1 }
    inWord = !space
  }
  if inWord { words += 1 }
  return (lines, words, text.count)
}
let path = CommandLine.arguments[1]
let (lines, words, bytes) = count([UInt8](FileManager.default.contents(atPath: path)!))
print(lines, words, bytes, path)
