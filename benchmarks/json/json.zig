// `json read|write|show <times> <file>` with the standard library. The types are put in front of this.
const std = @import("std");

pub fn main(init: std.process.Init) !void {
    const args = try init.minimal.args.toSlice(init.arena.allocator());
    const times = try std.fmt.parseInt(usize, args[2], 10);
    const text = try std.Io.Dir.cwd().readFileAlloc(init.io, args[3], init.arena.allocator(), .unlimited);
    const memory = std.heap.c_allocator;
    if (args[1][0] == 'r') for (0..times) |_| {
        const parsed = try std.json.parseFromSlice(Root, memory, text, .{});
        std.mem.doNotOptimizeAway(&parsed);
        parsed.deinit();
    };
    const parsed = try std.json.parseFromSlice(Root, memory, text, .{});
    if (args[1][0] == 'w') for (0..times) |_| {
        const written = try std.json.Stringify.valueAlloc(memory, parsed.value, .{});
        std.mem.doNotOptimizeAway(written.ptr);
        memory.free(written);
    };
    if (args[1][0] == 's') try std.Io.File.stdout().writeStreamingAll(init.io, try std.json.Stringify.valueAlloc(memory, parsed.value, .{}));
}
