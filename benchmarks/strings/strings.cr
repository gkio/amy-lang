words = [] of String
3_000_000.times { |i| words << "user-#{i % 1000}:#{i}" }
bytes = matches = 0
words.each do |word|
  bytes += word.bytesize
  matches += 1 if word.starts_with?("user-42")
end
puts "#{bytes} #{matches}"
