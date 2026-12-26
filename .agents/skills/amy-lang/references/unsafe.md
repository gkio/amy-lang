# Calling C

Inside `unsafe { }` the compiler checks neither addresses nor lengths, and a mistake there can break any other part of the
program. Keep it in small functions with safe parameters, and run them with `amy test --sanitize`.

```ts
extern library "z"                                     // links libz; without this line, the C library is there
extern function crc32(old: u64, bytes: Ptr<u8>, length: u32): u64

export function checksum(text: string): u64 {
  const bytes = text.bytes()
  if (bytes.length == 0) return 0                      // an empty array has no item 0 to point at
  unsafe { return crc32(0, __address(bytes[0]), bytes.length as u32) }
}
```

| | |
| --- | --- |
| `extern function name(a: i32, b: Ptr<u8>): i64` | declares it. Numbers, `bool`, enums, pointers and an `extern struct` go in and out. `void` for nothing |
| `extern struct Point { x: i32, y: i32 }` | has its fields where C has them. C gets a copy, or for a parameter `mut p: Point` the address, as for `Point *p`. In it: numbers, `bool`, pointers, `T[4]` and other such structs |
| `extern function printf(format: Ptr<u8>, ...): i32` | any number of arguments; give each its type: `25 as i32` for `%d`, an `i64` for `%lld` |
| `extern function abs as magnitude(n: i32): i32` | calls it `magnitude` here; so one function of C can be declared with several types |
| `extern library "z"`, `extern framework "AudioToolbox"` | only the name; the linker also looks into `LIBRARY_PATH` |
| `Ptr<T>` | an address, may be `null`; `p[i]` reads and writes it, `p as Ptr<u8>` changes its type |
| `__address(x)` | the address of a variable, a field or an item. It is good until that moves: not after a `push`. To change something through it, a function needs that as `mut` |
| `__text(pointer, length)` | borrows memory as text. Add `.clone()` to keep it. `length` must not be negative, so look first if C may return -1 |
| `let b: u8[4096] = __uninit()` | an array of a fixed length without zeros in it, for a buffer that is filled at once: 6 instead of 168 cycles for 4 KB. Write each item before you read it; with `--sanitize` they start as 170. Without `__uninit()`, it always starts with zeros |

- **Text for C** ends with `\0` and needs a variable that lives as long as C uses it:
  `const path = "/tmp/x\0"`, `const bytes = path.bytes()`, then `__address(bytes[0])`.
- **A buffer that C fills** is an array with items, not only with room: `let buffer: u8[4096]`, or `push` zeros first. Then pass
  `__address(buffer[0])` and `buffer.length`.
- **A struct for C** has to be an `extern struct`: others store their largest fields first. Nothing compares it with the one in C.
- **Errors**: C says by its result that it failed. Then, before anything else, `throw systemError("cannot open", path)` from
  `"system"`: it finds the reason itself, as in `cannot open x.txt: No such file or directory` with the code `ENOENT`.
- **Free what C gives you** in `mut drop()` of a struct that holds the pointer. A struct with a `Ptr` cannot go to another thread.

```ts
extern function qsort(items: Ptr<i64>, count: i64, size: i64, compare: (a: Ptr<i64>, b: Ptr<i64>) => i32): void

const xs = [3, 1, 2]
unsafe { qsort(__address(xs[0]), xs.length, 8, (a, b) => { unsafe { return a[0] < b[0] ? -1 : 1 } }) }
print(xs)                                              // [1, 2, 3]
```

A function for C can use no variables around it. Pass a pointer through the `data` parameter that C libraries have for this.

## Libraries for C

An `extern function` with a body is one that C can call by its name:

```ts
extern struct Point { x: i32, y: i32 }
extern function turned(p: Point): Point { return { x: -p.y, y: p.x } }

print(turned({ x: 3, y: 4 }).x)                        // -4
```

It takes and returns what C functions can, and cannot fail. `amy build --library shapes.amy` makes `libshapes.so`, or
`libshapes.dylib` on macOS, of all such functions in the file and in what it imports. That file has no statements at the top
level. There is no header: declare the functions in C yourself.

## Bytes to text

For example after decoding:

```ts
function textOf(bytes: u8[]): string {
  if (bytes.length == 0) return ""
  unsafe { return __text(__address(bytes[0]), bytes.length).clone() }
}
print(textOf([104, 105]))                              // hi
```
