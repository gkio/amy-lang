//! Memory for a process that compiles with many threads and ends soon. A thread takes large pieces and cuts them itself, so
//! threads do not wait for each other, and what it frees, it uses again. Nothing goes back to the system.
//!
//! The memory of the system stays in use for everything else, and until `start` is called.
use crate::memory;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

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
/// Up to this size, blocks are cut from what a larger one left behind, or from a `STRIP` of a piece.
const SMALL: usize = 2 << 10;
const STRIP: usize = 32 << 10;
/// The first class whose blocks are worth cutting. Until something needs one as a whole, small ones may have it.
const LARGE: usize = class(8 << 10).0;

struct Own {
    /// What is left of the piece that this thread took last.
    next: Cell<usize>,
    left: Cell<usize>,
    /// What is left of the strip or the freed block that small ones come from.
    near: Cell<usize>,
    near_left: Cell<usize>,
    /// One bit for each class from `LARGE` on that has a freed block.
    held: Cell<u128>,
    /// For every class of sizes, what was freed last. That starts with the address of what was freed before it.
    freed: [Cell<*mut u8>; CLASSES],
}

thread_local! {
    static OWN: Own = const { Own { next: Cell::new(0), left: Cell::new(0), near: Cell::new(0), near_left: Cell::new(0), held: Cell::new(0), freed: [const { Cell::new(null_mut()) }; CLASSES] } };
}

/// From now on, all threads take their memory here. Without enough addresses, nothing changes.
pub fn start() {
    if let Some(start) = memory::addresses(SIZE) {
        START.store(start, Ordering::Relaxed);
    }
}

/// Free blocks that a thread left behind, each with the address of the next one and its class.
static LEFT_BEHIND: AtomicPtr<(*mut u8, usize)> = AtomicPtr::new(null_mut());

/// Leaves the large free blocks of this thread to the next one that needs memory. Only for one that will hardly need any more.
pub fn leave() {
    OWN.with(|own| {
        let mut all = null_mut::<(*mut u8, usize)>();
        while own.held.get() != 0 {
            let class = own.held.get().trailing_zeros() as usize;
            let block = own.again(class).cast::<(*mut u8, usize)>();
            // SAFETY: the block is free, and large enough for this.
            unsafe { block.write((all.cast(), class)) };
            all = block;
        }
        LEFT_BEHIND.store(all, Ordering::Release);
    });
}

/// The class of a size, and the size that all of that class get: a multiple of 16, and from 128 on, of a quarter of the power of
/// two below it.
const fn class(size: usize) -> (usize, usize) {
    if size <= 128 {
        let count = size.div_ceil(ALIGNMENT);
        return (count, count * ALIGNMENT);
    }
    let power = (size - 1).ilog2() as usize;
    let quarters = ((size - 1) >> (power - 2)) + 1;
    (8 + (power - 7) * 4 + quarters - 4, quarters << (power - 2))
}

/// The size that all blocks of a class from `LARGE` on have.
fn size_of_class(class: usize) -> usize {
    let (power, quarters) = ((class - 9) / 4 + 7, (class - 9) % 4 + 5);
    quarters << (power - 2)
}

fn take(size: usize) -> Option<usize> {
    let at = TAKEN.fetch_add(size, Ordering::Relaxed);
    (at + size <= SIZE).then(|| START.load(Ordering::Relaxed) + at)
}

impl Own {
    /// The block of this class that was freed last, or null.
    fn again(&self, class: usize) -> *mut u8 {
        let first = self.freed[class].get();
        if !first.is_null() {
            // SAFETY: `dealloc` wrote the address of the next one there.
            let next = unsafe { first.cast::<*mut u8>().read() };
            self.freed[class].set(next);
            if class >= LARGE && next.is_null() {
                self.held.set(self.held.get() & !(1 << class));
            }
        }
        first
    }

    /// Notes a free block of this class.
    fn keep(&self, at: *mut u8, class: usize) {
        // SAFETY: nobody uses the block any more, and it has at least 16 bytes.
        unsafe { at.cast::<*mut u8>().write(self.freed[class].get()) };
        self.freed[class].set(at);
        if class >= LARGE {
            self.held.set(self.held.get() | 1 << class);
        }
    }

    /// Takes over what another thread left behind, unless a third one was faster.
    fn adopt(&self) {
        let mut next = LEFT_BEHIND.swap(null_mut(), Ordering::Acquire);
        while !next.is_null() {
            // SAFETY: `leave` wrote this there, and nobody else has the list any more.
            let (other, class) = unsafe { next.read() };
            self.keep(next.cast(), class);
            next = other.cast();
        }
    }

    /// Room for something that was never freed before.
    fn cut(&self, size: usize) -> *mut u8 {
        if size > SMALL {
            return self.cut_piece(size);
        }
        if size > self.near_left.get() {
            if self.held.get() == 0 && !LEFT_BEHIND.load(Ordering::Relaxed).is_null() {
                self.adopt();
            }
            // The smallest one, since large ones are harder to replace.
            let held = self.held.get().trailing_zeros() as usize;
            let (strip, size) = if held < CLASSES { (self.again(held), size_of_class(held)) } else { (self.cut_piece(STRIP), STRIP) };
            if strip.is_null() {
                return strip;
            }
            self.near.set(strip as usize);
            self.near_left.set(size);
        }
        let at = self.near.get();
        self.near.set(at + size);
        self.near_left.set(self.near_left.get() - size);
        at as *mut u8
    }

    fn cut_piece(&self, size: usize) -> *mut u8 {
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
            let first = own.again(class);
            if first.is_null() { own.cut(size) } else { first }
        })
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        if !is_own(at) {
            // SAFETY: the system gave it out.
            return unsafe { System.dealloc(at, layout) };
        }
        OWN.with(|own| own.keep(at, class(layout.size()).0));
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
        assert!(number < LARGE || size_of_class(number) == room);
        last = (number, room);
    }
    assert!(class(SIZE).0 < CLASSES);
}
