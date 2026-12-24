//! Yuku: `bench yuku <new|kept> <rounds> <file>`, see rust/src/main.rs.
const std = @import("std");
const yuku = @import("parser");

pub fn main(init: std.process.Init) !void {
    const io = init.io;
    var args = init.minimal.args.iterate();
    _ = args.skip();
    _ = args.next().?;
    const mode = args.next().?;
    const kept = std.mem.eql(u8, mode, "kept");
    const rounds = try std.fmt.parseInt(usize, args.next().?, 10);
    const path = args.next().?;
    const text = try std.Io.Dir.cwd().readFileAlloc(io, path, std.heap.smp_allocator, .unlimited);
    var memory = std.heap.ArenaAllocator.init(std.heap.smp_allocator);
    if (std.mem.eql(u8, mode, "list")) return list(io, &memory, rounds, text);
    const options: yuku.Options = .{ .lang = .fromPath(path), .source_type = .fromPath(path) };
    for (0..rounds) |_| {
        const start = std.Io.Clock.now(.awake, io);
        var tree = try yuku.parse(memory.allocator(), text, options);
        std.mem.doNotOptimizeAway(tree.nodes.len);
        const parsed = std.Io.Clock.now(.awake, io);
        std.debug.assert(!tree.hasErrors());
        tree.deinit();
        _ = memory.reset(if (kept) .retain_capacity else .free_all);
        const end = std.Io.Clock.now(.awake, io);
        var line: [64]u8 = undefined;
        try std.Io.File.stdout().writeStreamingAll(io, try std.fmt.bufPrint(&line, "{d} {d}\n", .{ start.durationTo(parsed).toNanoseconds(), parsed.durationTo(end).toNanoseconds() }));
    }
}

fn list(io: std.Io, memory: *std.heap.ArenaAllocator, rounds: usize, paths: []const u8) !void {
    for (0..@max(rounds, 1)) |_| {
        var nanoseconds: i96 = 0;
        var refused: usize = 0;
        var lines = std.mem.tokenizeScalar(u8, paths, '\n');
        while (lines.next()) |path| {
            const text = try std.Io.Dir.cwd().readFileAlloc(io, path, std.heap.smp_allocator, .unlimited);
            defer std.heap.smp_allocator.free(text);
            if (rounds == 0) continue;
            const start = std.Io.Clock.now(.awake, io);
            var tree = try yuku.parse(memory.allocator(), text, .{ .lang = .fromPath(path), .source_type = .fromPath(path) });
            std.mem.doNotOptimizeAway(tree.nodes.len);
            const fine = !tree.hasErrors();
            tree.deinit();
            _ = memory.reset(.retain_capacity);
            nanoseconds += start.durationTo(std.Io.Clock.now(.awake, io)).toNanoseconds();
            if (!fine) refused += 1;
        }
        var line: [64]u8 = undefined;
        try std.Io.File.stdout().writeStreamingAll(io, try std.fmt.bufPrint(&line, "{d} {d}\n", .{ nanoseconds, refused }));
    }
}
