//! Formats a file again and again: `zig-bench <library> <samples> <rounds> <file> <out>`. See bench.amy.
const std = @import("std");
const json = @import("json");

const allocator = std.heap.c_allocator;

fn worked() i64 {
    var time: std.c.timespec = undefined;
    _ = std.c.clock_gettime(.PROCESS_CPUTIME_ID, &time);
    return @as(i64, time.sec) * 1_000_000_000 + time.nsec;
}

fn startLine(out: *std.ArrayList(u8), depth: usize) !void {
    try out.append(allocator, '\n');
    try out.appendNTimes(allocator, ' ', depth * 2);
}

/// The scanner of the standard library checks the text, and what it went past is copied as it is.
fn scan(text: []const u8) ![]u8 {
    var scanner = std.json.Scanner.initCompleteInput(allocator, text);
    defer scanner.deinit();
    var out: std.ArrayList(u8) = .empty;
    try out.ensureTotalCapacity(allocator, text.len + text.len / 2);
    // For each object or array around this place, whether it is an object.
    var objects: std.ArrayList(bool) = .empty;
    defer objects.deinit(allocator);
    // Whether the object or array has an entry already, and whether its key was just written.
    var filled = false;
    var after_key = false;
    while (true) {
        const kind = try scanner.peekNextTokenType();
        const start = scanner.cursor;
        if (kind == .end_of_document) break;
        const depth = objects.items.len;
        if (kind == .object_end or kind == .array_end) {
            if (filled) try startLine(&out, depth - 1);
        } else if (after_key) {
            try out.appendSlice(allocator, ": ");
        } else if (depth > 0) {
            if (filled) try out.append(allocator, ',');
            try startLine(&out, depth);
        }
        // A text comes in parts if it has escapes.
        while (true) switch (try scanner.next()) {
            .partial_string, .partial_string_escaped_1, .partial_string_escaped_2, .partial_string_escaped_3, .partial_string_escaped_4 => {},
            else => break,
        };
        try out.appendSlice(allocator, text[start..scanner.cursor]);
        switch (kind) {
            .object_begin, .array_begin => {
                try objects.append(allocator, kind == .object_begin);
                filled = false;
                after_key = false;
            },
            .object_end, .array_end => {
                _ = objects.pop();
                filled = true;
            },
            else => {
                after_key = !after_key and depth > 0 and objects.items[depth - 1];
                filled = true;
            },
        }
    }
    try out.append(allocator, '\n');
    return out.toOwnedSlice(allocator);
}

/// Into a tree and back with the standard library. Numbers stay as they are, and escapes are written in another way.
fn stringify(text: []const u8) ![]u8 {
    const tree = try std.json.parseFromSlice(std.json.Value, allocator, text, .{ .parse_numbers = false });
    defer tree.deinit();
    var out: std.Io.Writer.Allocating = .init(allocator);
    try std.json.Stringify.value(tree.value, .{ .whitespace = .indent_2 }, &out.writer);
    try out.writer.writeByte('\n');
    return out.toOwnedSlice();
}

/// Into a tree and back with json.zig, which only writes without spaces. Numbers become f64 or i64.
fn dense(text: []const u8) ![]u8 {
    const tree = try json.decodeFromSlice(json.Value, allocator, text, .{});
    defer tree.deinit();
    return json.encodeAlloc(allocator, tree.value);
}

fn read(path: [*:0]const u8) ![]u8 {
    const file = std.c.fopen(path, "rb") orelse return error.NoFile;
    defer _ = std.c.fclose(file);
    var text: std.ArrayList(u8) = .empty;
    var block: [65536]u8 = undefined;
    while (true) {
        const count = std.c.fread(&block, 1, block.len, file);
        if (count == 0) return text.toOwnedSlice(allocator);
        try text.appendSlice(allocator, block[0..count]);
    }
}

extern "c" fn printf(format: [*:0]const u8, ...) c_int;

pub export fn main(count: c_int, words: [*][*:0]const u8) c_int {
    _ = count;
    run(words) catch return 1;
    return 0;
}

fn run(words: [*][*:0]const u8) !void {
    const format: *const fn ([]const u8) anyerror![]u8 = switch (words[1][0]) {
        's' => if (words[1][1] == 'c') &scan else &stringify,
        else => &dense,
    };
    const samples = try std.fmt.parseInt(usize, std.mem.span(words[2]), 10);
    const rounds = try std.fmt.parseInt(usize, std.mem.span(words[3]), 10);
    const text = try read(words[4]);
    var result: []u8 = &.{};
    for (0..samples) |_| {
        const start = worked();
        for (0..rounds) |_| {
            allocator.free(result);
            result = try format(text);
        }
        _ = printf("%lld\n", worked() - start);
    }
    const file = std.c.fopen(words[5], "wb") orelse return error.NoFile;
    if (std.c.fwrite(result.ptr, 1, result.len, file) != result.len) return error.Write;
    if (std.c.fclose(file) != 0) return error.Write;
}
