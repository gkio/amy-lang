// Multiplies arrays of arrays, with the loops as they are usually written.
const int n = 512;
int[][] a = Matrix(1), b = Matrix(2);
var c = new int[n][];
for (int i = 0; i < n; i++) c[i] = new int[n];
for (int round = 0; round < 4; round++) Multiply(a, b, c);
long sum = 0;
foreach (var row in c) foreach (int x in row) sum += x;
Console.WriteLine(sum);

static int[][] Matrix(int x)
{
    var rows = new int[n][];
    for (int i = 0; i < n; i++)
    {
        rows[i] = new int[n];
        for (int j = 0; j < n; j++)
        {
            x = x * 1103515245 + 12345;
            rows[i][j] = x >> 16 & 1023;
        }
    }
    return rows;
}

static void Multiply(int[][] a, int[][] b, int[][] c)
{
    for (int i = 0; i < n; i++)
        for (int k = 0; k < n; k++)
            for (int j = 0; j < n; j++) c[i][j] += a[i][k] * b[k][j];
}
