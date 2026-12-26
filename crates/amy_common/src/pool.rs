//! Flat storage for tree nodes. `Id<T>` stands in for `Box<T>` and `List<T>` for `Box<[T]>`, at
//! 4 and 8 bytes, with every node of a kind contiguous in memory and freed at once.
use std::marker::PhantomData;
use std::num::NonZeroU32;
use std::ops::{Index, IndexMut};

/// Index plus one, so `Option<Id<T>>` is also 4 bytes.
pub struct Id<T>(NonZeroU32, PhantomData<fn() -> T>);

impl<T> Id<T> {
    /// Which one it is of all in its pool.
    pub fn index(self) -> usize {
        self.0.get() as usize - 1
    }

    fn at(index: usize) -> Self {
        Id(NonZeroU32::new(index as u32 + 1).unwrap(), PhantomData)
    }
}

pub struct List<T> {
    start: u32,
    len: u32,
    marker: PhantomData<fn() -> T>,
}

// Derives would demand `T: Copy`, which neither needs.
impl<T> Clone for Id<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Id<T> {}
impl<T> Clone for List<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for List<T> {}

impl<T> Default for List<T> {
    fn default() -> Self {
        List { start: 0, len: 0, marker: PhantomData }
    }
}

impl<T> List<T> {
    pub fn ids(self) -> impl ExactSizeIterator<Item = Id<T>> {
        (self.start as usize..(self.start + self.len) as usize).map(Id::at)
    }
}

pub struct Pool<T>(Vec<T>);

impl<T> Default for Pool<T> {
    fn default() -> Self {
        Pool(Vec::new())
    }
}

impl<T> Pool<T> {
    pub fn add(&mut self, node: T) -> Id<T> {
        self.0.push(node);
        Id::at(self.0.len() - 1)
    }

    pub fn add_list(&mut self, nodes: Vec<T>) -> List<T> {
        let list = List { start: self.0.len() as u32, len: nodes.len() as u32, marker: PhantomData };
        self.0.extend(nodes);
        list
    }

    /// All nodes there are now, in the order in which they were added: parts come before the whole.
    pub fn ids(&self) -> impl Iterator<Item = Id<T>> + use<T> {
        (0..self.0.len()).map(Id::at)
    }
}

impl<T> Index<Id<T>> for Pool<T> {
    type Output = T;
    fn index(&self, id: Id<T>) -> &T {
        &self.0[id.0.get() as usize - 1]
    }
}

impl<T> IndexMut<Id<T>> for Pool<T> {
    fn index_mut(&mut self, id: Id<T>) -> &mut T {
        &mut self.0[id.0.get() as usize - 1]
    }
}

impl<T> Index<List<T>> for Pool<T> {
    type Output = [T];
    fn index(&self, list: List<T>) -> &[T] {
        &self.0[list.start as usize..][..list.len as usize]
    }
}
