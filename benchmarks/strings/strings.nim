import std/[strformat, strutils]

proc main() =
  var words: seq[string]
  for i in 0 ..< 3_000_000: words.add &"user-{i mod 1000}:{i}"
  var bytes, matches = 0
  for word in words:
    bytes += word.len
    if word.startsWith("user-42"): inc matches
  echo bytes, " ", matches

main()
