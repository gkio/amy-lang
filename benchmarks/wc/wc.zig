const std = @import("std");
const gpa = std.heap.smp_allocator;
const Counts = struct { lines: u64 = 0, words: u64 = 0, bytes: u64 };
fn count(text: []const u8) Counts {
    var counts: Counts = .{ .bytes = text.len };
    var in_word = false;
    for (text) |byte| {
        if (byte == '\n') counts.lines += 1;
        const space = byte == ' ' or (byte >= 9 and byte <= 13);
        if (in_word and space) counts.words += 1;
        in_word = !space;
    }
    if (in_word) counts.words += 1;
    return counts;
}
pub fn main(init: std.process.Init) !void {
    const args = try init.minimal.args.toSlice(init.arena.allocator());
    const text = try std.Io.Dir.cwd().readFileAlloc(init.io, args[1], gpa, .unlimited);
    defer gpa.free(text);
    const counts = count(text);
    var buffer: [4096]u8 = undefined;
    var out = std.Io.File.stdout().writerStreaming(init.io, &buffer);
    try out.interface.print("{d} {d} {d} {s}\n", .{ counts.lines, counts.words, counts.bytes, args[1] });
    try out.interface.flush();
}
