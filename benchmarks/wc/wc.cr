path = ARGV[0]
text = File.read(path)
lines = words = 0
in_word = false
text.each_byte do |b|
  lines += 1 if b == 10
  space = b == 32 || (9 <= b <= 13)
  words += 1 if in_word && space
  in_word = !space
end
words += 1 if in_word
puts "#{lines} #{words} #{text.bytesize} #{path}"
