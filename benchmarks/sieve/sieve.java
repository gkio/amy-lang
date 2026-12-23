class sieve {
  static long sieve(int limit) {
    boolean[] composite = new boolean[limit];
    long count = 0;
    for (int i = 2; i < limit; i++) {
      if (composite[i]) continue;
      count++;
      for (long j = (long) i * i; j < limit; j += i) composite[(int) j] = true;
    }
    return count;
  }
  public static void main(String[] args) {
    long total = 0;
    for (int round = 0; round < 20; round++) total += sieve(5000000 + round);
    System.out.println(total);
  }
}
