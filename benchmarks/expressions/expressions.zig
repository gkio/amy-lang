const std = @import("std");
const gpa = std.heap.smp_allocator;

const Expr = union(enum) {
    num: i64,
    add: *const [2]Expr,
    mul: *const [2]Expr,

    fn free(e: Expr) void {
        switch (e) {
            .num => {},
            .add, .mul => |parts| {
                parts[0].free();
                parts[1].free();
                gpa.destroy(parts);
            },
        }
    }
};

fn build(depth: i64, n: i64) error{OutOfMemory}!Expr {
    if (depth == 0) return .{ .num = @rem(n, 7) };
    const parts = try gpa.create([2]Expr);
    parts[0] = try build(depth - 1, n * 2 + 1);
    parts[1] = try build(depth - 1, n * 3 + 2);
    return if (@rem(n, 2) == 0) .{ .add = parts } else .{ .mul = parts };
}

fn evaluate(e: Expr) i64 {
    return switch (e) {
        .num => |value| value,
        .add => |parts| @rem(evaluate(parts[0]) + evaluate(parts[1]), 1000003),
        .mul => |parts| @rem(evaluate(parts[0]) * evaluate(parts[1]), 1000003),
    };
}

pub fn main(init: std.process.Init) !void {
    var sum: i64 = 0;
    var i: i64 = 0;
    while (i < 20) : (i += 1) {
        const e = try build(18, i);
        defer e.free();
        sum += evaluate(e);
    }
    var buffer: [64]u8 = undefined;
    var out = std.Io.File.stdout().writerStreaming(init.io, &buffer);
    try out.interface.print("{d}\n", .{sum});
    try out.interface.flush();
}
