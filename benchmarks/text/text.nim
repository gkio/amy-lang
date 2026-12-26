import std/[os, strutils]

proc main() =
  let text = readFile(paramStr(1))

  var found = 0
  var at = text.find("the")
  while at >= 0:
    inc found
    at = text.find("the", at + 1)
  echo found

  echo text.replace("an", "the").len

  let words = text[0 ..< 20_000_000].split(' ')
  var longest = 0
  for word in words: longest = max(longest, word.len)
  echo words.len
  echo longest

main()
