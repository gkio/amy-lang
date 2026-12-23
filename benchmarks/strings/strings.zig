const std = @import("std");
const gpa = std.heap.smp_allocator;
pub fn main(init: std.process.Init) !void {
    var words: std.ArrayList([]const u8) = .empty;
    defer {
        for (words.items) |word| gpa.free(word);
        words.deinit(gpa);
    }
    for (0..3000000) |i| try words.append(gpa, try std.fmt.allocPrint(gpa, "user-{d}:{d}", .{ i % 1000, i }));
    var bytes: usize = 0;
    var matches: usize = 0;
    for (words.items) |word| {
        bytes += word.len;
        if (std.mem.eql(u8, word[0..7], "user-42")) matches += 1;
    }
    var buffer: [64]u8 = undefined;
    var out = std.Io.File.stdout().writerStreaming(init.io, &buffer);
    try out.interface.print("{d} {d}\n", .{ bytes, matches });
    try out.interface.flush();
}
