class collatz {
  static long longest(long limit) {
    long best = 0, at = 0;
    for (long i = 1; i < limit; i++) {
      long n = i, steps = 0;
      while (n != 1) { n = n % 2 == 0 ? n / 2 : 3 * n + 1; steps++; }
      if (steps > best) { best = steps; at = i; }
    }
    return at;
  }
  public static void main(String[] args) { System.out.print(longest(1000000)); }
}
