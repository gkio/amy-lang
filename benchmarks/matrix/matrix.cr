# Multiplies arrays of arrays, with the loops as they are usually written.
def matrix(n, seed : Int32)
  x = seed
  # `&*` and `&+` wrap around.
  Array.new(n) { Array.new(n) { x = x &* 1103515245 &+ 12345; x >> 16 & 1023 } }
end

def multiply(a, b, c, n)
  n.times do |i|
    n.times do |k|
      n.times { |j| c[i][j] += a[i][k] * b[k][j] }
    end
  end
end

n = 512
a = matrix(n, 1)
b = matrix(n, 2)
c = Array.new(n) { Array.new(n, 0) }
4.times { multiply(a, b, c, n) }
puts c.sum(&.sum(0_i64))
