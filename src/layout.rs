//! Size, alignment and field offsets of every type.
use crate::check::Fields;
use crate::types::{Ty, Types, T};
use std::collections::HashMap;

pub struct Layout {
    pub size: u64,
    pub align: u64,
    /// Offset of each field, in declaration order.
    pub offsets: Vec<u64>,
}

/// Lays out every struct type, and those that hold what a closure uses. None contains itself; the checker guarantees it.
pub fn layouts(types: &Types, fields: &HashMap<Ty, Fields>) -> HashMap<Ty, Layout> {
    let mut done = HashMap::new();
    for ty in fields.keys() {
        size_align(types, fields, &mut done, *ty);
    }
    done
}

/// Size and alignment of a type without fields.
pub fn scalar(types: &Types, t: Ty) -> Option<(u64, u64)> {
    let size = match types.kind(t) {
        T::Void | T::Never => return Some((0, 1)),
        T::Struct(..) | T::Closure(..) => return None,
        T::Ref(inner) if types.is_slice(*inner) => return Some((16, 8)),
        T::Bool | T::Enum(_) => 1,
        T::Int { bits, .. } | T::Float(bits) => *bits as u64 / 8,
        T::Ptr(_) | T::Ref(_) | T::Mut(_) => 8,
        t => unreachable!("{t:?} has no size yet"),
    };
    Some((size, size))
}

fn size_align(types: &Types, fields: &HashMap<Ty, Fields>, done: &mut HashMap<Ty, Layout>, t: Ty) -> (u64, u64) {
    if let Some(scalar) = scalar(types, t) {
        return scalar;
    }
    if let Some(layout) = done.get(&t) {
        return (layout.size, layout.align);
    }
    let sizes: Vec<_> = fields[&t].iter().map(|(_, f)| size_align(types, fields, done, *f)).collect();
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
    // Never zero, so that every item of an array has an address of its own.
    let size = end.next_multiple_of(align).max(1);
    done.insert(t, Layout { size, align, offsets });
    (size, align)
}
