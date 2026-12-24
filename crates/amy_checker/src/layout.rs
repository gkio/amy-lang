//! Size, alignment and field offsets of every type.
use amy_ast::intern::{Map, Set};
use crate::Shapes;
use amy_hir::types::{Ty, Types, T};

pub struct Layout {
    pub size: u64,
    pub align: u64,
    /// Offset of each field, in declaration order.
    pub offsets: Vec<u64>,
    /// For a choice, where the byte is that tells which member it is, starting from 1, or 0 for null. A `T | null`
    /// whose value is in a box has none: the address of the box is null as well.
    pub tag: Option<u64>,
}

/// Lays out every struct type and choice, and those that hold what a closure uses. None contains itself other than in
/// a box; the checker guarantees it.
pub fn layouts(types: &Types, shapes: &Shapes) -> Map<Ty, Layout> {
    let mut done = Map::default();
    for ty in shapes.fields.keys() {
        size_align(types, shapes, &mut done, *ty);
    }
    done
}

/// How many bytes a value of type `t` takes, all parts of which are recorded.
pub fn size(types: &Types, shapes: &Shapes, t: Ty) -> u64 {
    size_align(types, shapes, &mut Map::default(), t).0
}

/// The types of values that are in a union or a box, whole or as a part. Where one was, there can be one of another type
/// next.
pub fn sharing(types: &Types, shapes: &Shapes) -> Set<Ty> {
    let mut found = Set::default();
    let mut next: Vec<Ty> = shapes.fields.keys().copied().filter(|t| types.is_union(*t) || shapes.recursive.contains(t)).collect();
    while let Some(ty) = next.pop() {
        if found.insert(ty) {
            next.extend(shapes.fields.get(&ty).into_iter().flat_map(|fields| fields.iter().map(|(_, field)| *field)));
        }
    }
    found
}

/// Size and alignment of a type without fields.
pub fn scalar(types: &Types, t: Ty) -> Option<(u64, u64)> {
    let size = match types.kind(t) {
        T::Void | T::Never => return Some((0, 1)),
        T::Struct(..) | T::Fixed(..) | T::Option(_) | T::Union(..) | T::Closure(..) => return None,
        T::Ref(inner) if types.is_slice(*inner) => return Some((16, 8)),
        T::Bool | T::Enum(_) => 1,
        T::Int { bits, .. } | T::Float(bits) => *bits as u64 / 8,
        T::Ptr(_) | T::Ref(_) | T::Mut(_) | T::ForC(..) | T::Function(..) => 8,
        t => unreachable!("{t:?} has no size yet"),
    };
    Some((size, size))
}

fn size_align(types: &Types, shapes: &Shapes, done: &mut Map<Ty, Layout>, t: Ty) -> (u64, u64) {
    if let Some(scalar) = scalar(types, t) {
        return scalar;
    }
    if let Some(layout) = done.get(&t) {
        return (layout.size, layout.align);
    }
    let layout = match types.kind(t) {
        T::Option(_) if shapes.is_boxed(t, 0) => Layout { size: 8, align: 8, offsets: Vec::new(), tag: None },
        // A union has no member 0, so that can stand for null.
        T::Option(inner) if types.is_union(*inner) => {
            let (size, align) = size_align(types, shapes, done, *inner);
            Layout { size, align, offsets: Vec::new(), tag: done[inner].tag }
        }
        T::Option(_) | T::Union(..) => {
            let (mut size, mut align) = (0, 1);
            for (i, (_, member)) in shapes.fields[&t].iter().enumerate() {
                let member = if shapes.is_boxed(t, i) { (8, 8) } else { size_align(types, shapes, done, *member) };
                (size, align) = (size.max(member.0), align.max(member.1));
            }
            Layout { size: (size + 1).next_multiple_of(align), align, offsets: Vec::new(), tag: Some(size) }
        }
        // Its field is any one of its items.
        T::Fixed(item, length) => {
            let (size, align) = size_align(types, shapes, done, *item);
            Layout { size: size * length, align, offsets: vec![0], tag: None }
        }
        _ => {
            let sizes: Vec<_> = shapes.fields[&t].iter().map(|(_, f)| size_align(types, shapes, done, *f)).collect();
            structure(&sizes, shapes.for_c.contains(&t))
        }
    };
    let result = (layout.size, layout.align);
    done.insert(t, layout);
    result
}

/// Lays out a struct whose fields have these sizes and alignments.
fn structure(sizes: &[(u64, u64)], in_order: bool) -> Layout {
    // Widest alignment first leaves no gaps between fields. The sort is stable, so fields of
    // equal alignment stay in the order they were written.
    let mut order: Vec<_> = (0..sizes.len()).collect();
    if !in_order {
        order.sort_by_key(|i| std::cmp::Reverse(sizes[*i].1));
    }
    let (mut end, mut offsets) = (0u64, vec![0; sizes.len()]);
    for i in order {
        offsets[i] = end.next_multiple_of(sizes[i].1);
        end = offsets[i] + sizes[i].0;
    }
    let align = sizes.iter().map(|s| s.1).max().unwrap_or(1);
    // Never zero, so that every item of an array has an address of its own.
    let size = end.next_multiple_of(align).max(1);
    Layout { size, align, offsets, tag: None }
}
