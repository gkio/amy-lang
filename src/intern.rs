//! Interned names: equal text means equal `Name`, so comparing names is one integer compare.
use crate::lex::KEYWORDS;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::hash::{BuildHasherDefault, Hasher};
use std::marker::PhantomData;

/// The marker keeps a `Name` on the thread whose interner created it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Name(u32, PhantomData<*const ()>);

struct Interner {
    ids: HashMap<&'static str, Name, BuildHasherDefault<FxHasher>>,
    texts: Vec<&'static str>,
}

impl Interner {
    fn intern(&mut self, text: &'static str) -> Name {
        *self.ids.entry(text).or_insert_with(|| {
            self.texts.push(text);
            Name(self.texts.len() as u32 - 1, PhantomData)
        })
    }
}

thread_local! {
    /// Keywords come first, so a name's index tells whether it is one.
    static INTERNER: RefCell<Interner> = RefCell::new({
        let mut interner = Interner { ids: HashMap::default(), texts: Vec::new() };
        for (text, _) in KEYWORDS {
            interner.intern(text);
        }
        interner
    });
}

impl Name {
    /// Source text lives as long as the process, so names borrow from it instead of copying.
    pub fn new(text: &'static str) -> Name {
        INTERNER.with_borrow_mut(|i| i.intern(text))
    }

    pub fn text(self) -> &'static str {
        INTERNER.with_borrow(|i| i.texts[self.0 as usize])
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
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.mix(u64::from_le_bytes(chunk.try_into().unwrap()));
        }
        let mut tail = [0; 8];
        tail[..chunks.remainder().len()].copy_from_slice(chunks.remainder());
        self.mix(u64::from_le_bytes(tail));
    }

    fn write_u32(&mut self, n: u32) {
        self.mix(n as u64);
    }

    /// The table indexes with the low bits, which a multiply leaves weakest.
    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}
