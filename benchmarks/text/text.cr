text = File.read(ARGV[0])

found = 0
# In bytes, as the others do: `index` counts the letters from the start each time.
at = text.byte_index("the")
while at
  found += 1
  at = text.byte_index("the", at + 1)
end
puts found

puts text.gsub("an", "the").bytesize

words = text[0, 20_000_000].split(' ')
puts words.size
puts words.max_of(&.bytesize)
