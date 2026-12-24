//! Memory for a process that compiles with many threads and ends soon. A thread takes large pieces and cuts them itself, so
//! threads do not wait for each other, and what it frees, it uses again. Nothing goes back to the system.
//!
//! The memory of the system stays in use for everything else, and until `start` is called.
use crate::memory;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct Heap;

/// Where the memory is, or 0, and how much of it has been taken.
static START: AtomicUsize = AtomicUsize::new(0);
static TAKEN: AtomicUsize = AtomicUsize::new(0);
/// More than a computer has. Only what is used takes memory.
const SIZE: usize = 64 << 30;
/// What a thread takes at once. It is as large as the large pages of processors.
const PIECE: usize = 2 << 20;
/// Everything here starts at a multiple of this.
const ALIGNMENT: usize = 16;
const CLASSES: usize = 128;

struct Own {
    /// What is left of the piece that this thread took last.
    next: Cell<usize>,
    left: Cell<usize>,
    /// For every class of sizes, what was freed last. That starts with the address of what was freed before it.
    freed: [Cell<*mut u8>; CLASSES],
}

thread_local! {
    static OWN: Own = const { Own { next: Cell::new(0), left: Cell::new(0), freed: [const { Cell::new(null_mut()) }; CLASSES] } };
}

/// From now on, all threads take their memory here. Without enough addresses, nothing changes.
pub fn start() {
    if let Some(start) = memory::addresses(SIZE) {
        START.store(start, Ordering::Relaxed);
    }
}

/// The class of a size, and the size that all of that class get: a multiple of 16, and from 128 on, of a quarter of the power of
/// two below it.
fn class(size: usize) -> (usize, usize) {
    if size <= 128 {
        let count = size.div_ceil(ALIGNMENT);
        return (count, count * ALIGNMENT);
    }
    let power = (size - 1).ilog2() as usize;
    let quarters = ((size - 1) >> (power - 2)) + 1;
    (8 + (power - 7) * 4 + quarters - 4, quarters << (power - 2))
}

fn take(size: usize) -> Option<usize> {
    let at = TAKEN.fetch_add(size, Ordering::Relaxed);
    (at + size <= SIZE).then(|| START.load(Ordering::Relaxed) + at)
}

impl Own {
    fn cut(&self, size: usize) -> *mut u8 {
        if size > self.left.get() {
            if size > PIECE / 4 {
                return take(size).map_or(null_mut(), |at| at as *mut u8);
            }
            let Some(piece) = take(PIECE) else { return null_mut() };
            self.next.set(piece);
            self.left.set(PIECE);
        }
        let at = self.next.get();
        self.next.set(at + size);
        self.left.set(self.left.get() - size);
        at as *mut u8
    }
}

/// Whether it came from here.
fn is_own(at: *mut u8) -> bool {
    let start = START.load(Ordering::Relaxed);
    start != 0 && (at as usize).wrapping_sub(start) < SIZE
}

// SAFETY: a block is as large as its class, which follows from the layout, and starts at a multiple of 16, since pieces and
// classes are multiples of it. It is given out again only after it was freed, and is in one list then.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if START.load(Ordering::Relaxed) == 0 || layout.align() > ALIGNMENT || layout.size() > SIZE {
            // SAFETY: the caller keeps to the same rules.
            return unsafe { System.alloc(layout) };
        }
        let (class, size) = class(layout.size());
        OWN.with(|own| {
            let first = own.freed[class].get();
            if first.is_null() {
                return own.cut(size);
            }
            // SAFETY: `dealloc` wrote the address of the next one there.
            own.freed[class].set(unsafe { first.cast::<*mut u8>().read() });
            first
        })
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        if !is_own(at) {
            // SAFETY: the system gave it out.
            return unsafe { System.dealloc(at, layout) };
        }
        OWN.with(|own| {
            let freed = &own.freed[class(layout.size()).0];
            // SAFETY: nobody uses the block any more, and it has at least 16 bytes.
            unsafe { at.cast::<*mut u8>().write(freed.get()) };
            freed.set(at);
        });
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller keeps to the rules, and both blocks have room for what is copied.
        unsafe {
            if !is_own(at) {
                return System.realloc(at, layout, size);
            }
            if class(size) == class(layout.size()) {
                return at;
            }
            let new = self.alloc(Layout::from_size_align_unchecked(size, layout.align()));
            if !new.is_null() {
                new.copy_from_nonoverlapping(at, size.min(layout.size()));
                self.dealloc(at, layout);
            }
            new
        }
    }
}

#[test]
fn classes_have_room_for_their_sizes() {
    let mut last = (0, 0);
    for size in 1..100_000 {
        let (number, room) = class(size);
        assert!(room >= size && room.is_multiple_of(ALIGNMENT) && room <= size + ALIGNMENT.max(size / 4));
        assert!((number, room) == last || number == last.0 + 1 && room > last.1, "{size}");
        last = (number, room);
    }
    assert!(class(SIZE).0 < CLASSES);
}
