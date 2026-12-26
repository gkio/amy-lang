import std/os

proc main() =
  let path = paramStr(1)
  let text = readFile(path)
  var lines, words = 0
  var inWord = false
  for c in text:
    if c == '\n': inc lines
    let space = c == ' ' or c in '\t' .. '\r'
    if inWord and space: inc words
    inWord = not space
  if inWord: inc words
  echo lines, " ", words, " ", text.len, " ", path

main()
