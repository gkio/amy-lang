// Multiplies arrays of arrays, with the loops as they are usually written.
class matrix {
    static int[][] create(int n, int x) {
        int[][] rows = new int[n][n];
        for (int[] row : rows) {
            for (int j = 0; j < n; j++) {
                x = x * 1103515245 + 12345;
                row[j] = x >> 16 & 1023;
            }
        }
        return rows;
    }

    static void multiply(int[][] a, int[][] b, int[][] c, int n) {
        for (int i = 0; i < n; i++) for (int k = 0; k < n; k++) for (int j = 0; j < n; j++) c[i][j] += a[i][k] * b[k][j];
    }

    public static void main(String[] args) {
        int n = 512;
        int[][] a = create(n, 1), b = create(n, 2), c = new int[n][n];
        for (int round = 0; round < 4; round++) multiply(a, b, c, n);
        long sum = 0;
        for (int[] row : c) for (int x : row) sum += x;
        System.out.println(sum);
    }
}
