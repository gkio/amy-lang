class sort {
  static void quicksort(long[] xs, int low, int high) {
    if (low >= high) return;
    long pivot = xs[(low + high) / 2];
    int i = low, j = high;
    while (i <= j) {
      while (xs[i] < pivot) i++;
      while (xs[j] > pivot) j--;
      if (i <= j) { long x = xs[i]; xs[i] = xs[j]; xs[j] = x; i++; j--; }
    }
    quicksort(xs, low, j);
    quicksort(xs, i, high);
  }
  public static void main(String[] args) {
    long[] xs = new long[4];
    int length = 0;
    long seed = 42;
    for (int i = 0; i < 5000000; i++) {
      seed = seed * 16807 % 2147483647;
      if (length == xs.length) xs = java.util.Arrays.copyOf(xs, length * 2);
      xs[length++] = seed;
    }
    quicksort(xs, 0, length - 1);
    long check = 0;
    for (int i = 0; i < length; i += 1000) check = (check * 31 + xs[i]) % 1000000007;
    System.out.println(check);
  }
}
