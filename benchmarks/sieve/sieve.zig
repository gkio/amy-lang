const std = @import("std");
const gpa = std.heap.smp_allocator;
fn sieve(limit: usize) !usize {
    var composite = try std.ArrayList(bool).initCapacity(gpa, limit);
    defer composite.deinit(gpa);
    for (0..limit) |_| try composite.append(gpa, false);
    var count: usize = 0;
    for (2..limit) |i| {
        if (composite.items[i]) continue;
        count += 1;
        var j = i * i;
        while (j < limit) : (j += i) composite.items[j] = true;
    }
    return count;
}
pub fn main(init: std.process.Init) !void {
    var total: usize = 0;
    for (0..20) |round| total += try sieve(5000000 + round);
    var buffer: [64]u8 = undefined;
    var out = std.Io.File.stdout().writerStreaming(init.io, &buffer);
    try out.interface.print("{d}\n", .{total});
    try out.interface.flush();
}
