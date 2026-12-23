const std = @import("std");
pub fn main(init: std.process.Init) !void {
    var buffer: [4096]u8 = undefined;
    var out = std.Io.File.stdout().writerStreaming(init.io, &buffer);
    for (0..2000000) |i| try out.interface.print("{d} {d}\n", .{ i, i * i });
    try out.interface.flush();
}
