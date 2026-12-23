const std = @import("std");
fn longest(limit: i64) i64 {
    var best: i64 = 0;
    var at: i64 = 0;
    var i: i64 = 1;
    while (i < limit) : (i += 1) {
        var n = i;
        var steps: i64 = 0;
        while (n != 1) : (steps += 1) n = if (@rem(n, 2) == 0) @divTrunc(n, 2) else 3 * n + 1;
        if (steps > best) {
            best = steps;
            at = i;
        }
    }
    return at;
}
pub fn main(init: std.process.Init) !void {
    var buffer: [64]u8 = undefined;
    var out = std.Io.File.stdout().writerStreaming(init.io, &buffer);
    try out.interface.print("{d}", .{longest(1000000)});
    try out.interface.flush();
}
