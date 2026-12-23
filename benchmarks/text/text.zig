const std = @import("std");
const gpa = std.heap.smp_allocator;
pub fn main(init: std.process.Init) !void {
    const args = try init.minimal.args.toSlice(init.arena.allocator());
    const text = try std.Io.Dir.cwd().readFileAlloc(init.io, args[1], gpa, .unlimited);
    defer gpa.free(text);
    var found: usize = 0;
    var at = std.mem.find(u8, text, "the");
    while (at) |here| : (at = std.mem.findPos(u8, text, here + 1, "the")) found += 1;
    const replaced = try std.mem.replaceOwned(u8, gpa, text, "an", "the");
    defer gpa.free(replaced);
    var words: std.ArrayList([]const u8) = .empty;
    defer {
        for (words.items) |word| gpa.free(word);
        words.deinit(gpa);
    }
    var parts = std.mem.splitScalar(u8, text[0..20000000], ' ');
    while (parts.next()) |part| try words.append(gpa, try gpa.dupe(u8, part));
    var longest: usize = 0;
    for (words.items) |word| longest = @max(longest, word.len);
    var buffer: [128]u8 = undefined;
    var out = std.Io.File.stdout().writerStreaming(init.io, &buffer);
    try out.interface.print("{d}\n{d}\n{d}\n{d}\n", .{ found, replaced.len, words.items.len, longest });
    try out.interface.flush();
}
