const std = @import("std");
const gpa = std.heap.smp_allocator;
fn quicksort(xs: []i64, low: i64, high: i64) void {
    if (low >= high) return;
    const pivot = xs[@intCast(@divTrunc(low + high, 2))];
    var i = low;
    var j = high;
    while (i <= j) {
        while (xs[@intCast(i)] < pivot) i += 1;
        while (xs[@intCast(j)] > pivot) j -= 1;
        if (i <= j) {
            const x = xs[@intCast(i)];
            xs[@intCast(i)] = xs[@intCast(j)];
            xs[@intCast(j)] = x;
            i += 1;
            j -= 1;
        }
    }
    quicksort(xs, low, j);
    quicksort(xs, i, high);
}
pub fn main(init: std.process.Init) !void {
    var xs: std.ArrayList(i64) = .empty;
    defer xs.deinit(gpa);
    var seed: i64 = 42;
    for (0..5000000) |_| {
        seed = @rem(seed * 16807, 2147483647);
        try xs.append(gpa, seed);
    }
    quicksort(xs.items, 0, @intCast(xs.items.len - 1));
    var check: i64 = 0;
    var i: usize = 0;
    while (i < xs.items.len) : (i += 1000) check = @rem(check * 31 + xs.items[i], 1000000007);
    var buffer: [64]u8 = undefined;
    var out = std.Io.File.stdout().writerStreaming(init.io, &buffer);
    try out.interface.print("{d}\n", .{check});
    try out.interface.flush();
}
