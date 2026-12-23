//! Size, alignment and field offsets of every type.
use crate::check::StructDef;
use crate::types::{Ty, Types, T};

pub struct Layout {
    pub size: u64,
    pub align: u64,
    /// Offset of each field, in declaration order.
    pub offsets: Vec<u64>,
}

pub struct Layouts(Vec<Layout>);

impl Layouts {
    /// `structs` must not contain themselves; the checker guarantees it.
    pub fn new(types: &Types, structs: &[StructDef]) -> Self {
        let mut done: Vec<Option<Layout>> = structs.iter().map(|_| None).collect();
        for id in 0..structs.len() {
            place_fields(types, structs, &mut done, id);
        }
        Layouts(done.into_iter().flatten().collect())
    }

    pub fn of_struct(&self, id: usize) -> &Layout {
        &self.0[id]
    }
}

fn place_fields(types: &Types, structs: &[StructDef], done: &mut Vec<Option<Layout>>, id: usize) -> (u64, u64) {
    if let Some(layout) = &done[id] {
        return (layout.size, layout.align);
    }
    let sizes: Vec<_> = structs[id].fields.iter().map(|(_, t)| size_align(types, structs, done, *t)).collect();
    // Widest alignment first leaves no gaps between fields. The sort is stable, so fields of
    // equal alignment stay in the order they were written.
    let mut order: Vec<_> = (0..sizes.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse(sizes[*i].1));
    let (mut end, mut offsets) = (0, vec![0; sizes.len()]);
    for i in order {
        offsets[i] = end;
        end += sizes[i].0;
    }
    let align = sizes.iter().map(|s| s.1).max().unwrap_or(1);
    let size = end.next_multiple_of(align);
    done[id] = Some(Layout { size, align, offsets });
    (size, align)
}

fn size_align(types: &Types, structs: &[StructDef], done: &mut Vec<Option<Layout>>, t: Ty) -> (u64, u64) {
    let size = match types.kind(t) {
        T::Bool => 1,
        T::Int { bits, .. } | T::Float(bits) => *bits as u64 / 8,
        T::Struct(id, _) => return place_fields(types, structs, done, *id),
        t => unreachable!("{t:?} cannot be stored in a struct"),
    };
    (size, size)
}
