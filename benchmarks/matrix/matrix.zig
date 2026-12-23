// Multiplies arrays of arrays, with the loops as they are usually written.
const std = @import("std");
const gpa = std.heap.smp_allocator;

fn matrix(n: usize, seed: i32) ![][]i32 {
    var x = seed;
    const rows = try gpa.alloc([]i32, n);
    for (rows) |*row| {
        row.* = try gpa.alloc(i32, n);
        for (row.*) |*item| {
            x = x *% 1103515245 +% 12345;
            item.* = x >> 16 & 1023;
        }
    }
    return rows;
}

fn multiply(a: []const []const i32, b: []const []const i32, c: []const []i32, n: usize) void {
    for (0..n) |i| for (0..n) |k| for (0..n) |j| {
        c[i][j] += a[i][k] * b[k][j];
    };
}

pub fn main(init: std.process.Init) !void {
    const n = 512;
    const a = try matrix(n, 1);
    const b = try matrix(n, 2);
    const c = try gpa.alloc([]i32, n);
    for (c) |*row| {
        row.* = try gpa.alloc(i32, n);
        @memset(row.*, 0);
    }
    for (0..4) |_| multiply(a, b, c, n);
    var sum: i64 = 0;
    for (c) |row| for (row) |x| {
        sum += x;
    };
    var buffer: [64]u8 = undefined;
    var out = std.Io.File.stdout().writerStreaming(init.io, &buffer);
    try out.interface.print("{d}\n", .{sum});
    try out.interface.flush();
}
