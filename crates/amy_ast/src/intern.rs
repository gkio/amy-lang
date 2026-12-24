//! Interned names: equal text means equal `Name`, so comparing names is one integer compare.
use crate::symbol::KEYWORDS;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// An index into `TEXTS`. Only names made by the same thread can be compared, and shared ones, but every thread can read them.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Name(u32);

/// Every thread fills chunks of its own, but the first one, which has the keywords, is for all.
type Chunk = Box<[OnceLock<&'static str>]>;
const CHUNK: usize = 1 << 10;
static TEXTS: [OnceLock<Chunk>; 1 << 14] = [const { OnceLock::new() }; 1 << 14];
/// How many chunks are taken.
static CHUNKS: AtomicUsize = AtomicUsize::new(1);

fn new_chunk() -> Chunk {
    (0..CHUNK).map(|_| OnceLock::new()).collect()
}

/// Maps and sets for what the compiler makes itself, which nobody can choose to be slow.
pub type Map<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;
pub type Set<T> = HashSet<T, BuildHasherDefault<FxHasher>>;

struct Interner {
    ids: Map<&'static str, Name>,
    /// The chunk to put new names in, and how many it has.
    chunk: usize,
    used: usize,
}

impl Interner {
    /// Keywords come first, so a name's index tells whether it is one.
    fn new() -> Interner {
        if let Some(names) = SHARED.get() {
            return Interner { ids: names.clone(), chunk: 0, used: CHUNK };
        }
        let keywords = TEXTS[0].get_or_init(|| {
            let chunk = new_chunk();
            chunk.iter().zip(KEYWORDS).for_each(|(place, (text, _))| place.set(text).expect("it is new"));
            chunk
        });
        let ids = (0..).zip(keywords.iter().map_while(OnceLock::get)).map(|(index, text)| (*text, Name(index))).collect();
        Interner { ids, chunk: 0, used: CHUNK }
    }

    fn intern(&mut self, text: &'static str) -> Name {
        if let Some(name) = self.ids.get(text) {
            return *name;
        }
        let name = self.add(text);
        self.ids.insert(text, name);
        name
    }

    fn add(&mut self, text: &'static str) -> Name {
        if self.used == CHUNK {
            (self.chunk, self.used) = (CHUNKS.fetch_add(1, Ordering::Relaxed), 0);
        }
        TEXTS[self.chunk].get_or_init(new_chunk)[self.used].set(text).expect("no other thread has this chunk");
        self.used += 1;
        Name((self.chunk * CHUNK + self.used - 1) as u32)
    }
}

thread_local! {
    static INTERNER: RefCell<Interner> = RefCell::new(Interner::new());
}

/// The names that all threads begin with.
static SHARED: OnceLock<Map<&'static str, Name>> = OnceLock::new();

/// Gives the names of this thread to all that make their first one after this.
pub fn share() {
    let names = INTERNER.with_borrow(|interner| interner.ids.clone());
    assert!(SHARED.set(names).is_ok(), "only one thread can share its names");
}

impl Name {
    /// Source text lives as long as the process, so names borrow from it instead of copying.
    pub fn new(text: &'static str) -> Name {
        INTERNER.with_borrow_mut(|i| i.intern(text))
    }

    /// For text that only this name has and that nobody looks for. It is not equal to any other.
    pub fn unique(text: String) -> Name {
        INTERNER.with_borrow_mut(|i| i.add(text.leak()))
    }

    pub fn text(self) -> &'static str {
        let index = self.index();
        TEXTS[index / CHUNK].get().and_then(|chunk| chunk[index % CHUNK].get()).expect("every name has a text")
    }

    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.text())
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Debug::fmt(self.text(), f)
    }
}

/// The multiply-rotate hash rustc uses. The standard hasher resists collision attacks, which a
/// compiler reading its user's own source does not need.
#[derive(Default)]
pub struct FxHasher(u64);

impl FxHasher {
    fn mix(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

impl Hasher for FxHasher {
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks();
        for word in words {
            self.mix(u64::from_le_bytes(*word));
        }
        let mut tail = [0; 8];
        tail[..rest.len()].copy_from_slice(rest);
        self.mix(u64::from_le_bytes(tail));
    }

    fn write_u32(&mut self, n: u32) {
        self.mix(n as u64);
    }

    fn write_usize(&mut self, n: usize) {
        self.mix(n as u64);
    }

    fn write_isize(&mut self, n: isize) {
        self.mix(n as u64);
    }

    /// The table indexes with the low bits, which a multiply leaves weakest.
    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}
