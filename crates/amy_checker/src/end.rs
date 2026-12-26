//! Leaves out what would only free memory at the very end of the program: the system takes all of it back at once, and faster.
//!
//! That is what comes last at the top level, up to the last thing that somebody could notice, such as a file that is closed or a
//! group that waits for its tasks. Whatever is freed before that stays, since what comes after it can need the memory.
use crate::facts::{Works, CHANGES, LOUD};
use crate::{node, Program};
use amy_ast::intern::Set;
use amy_common::source::Sources;
use amy_hir::types::{Ty, ARRAY, MAP, STRING, T, VOID};
use amy_hir::{E, K};

/// For a program that ends when its top level does. Returns how many variables are not freed.
pub fn leave(program: &mut Program, sources: &Sources) -> usize {
    let mut works = Works::default();
    let mut left = 0;
    for i in 0..program.mains.len() {
        let mut code = std::mem::replace(&mut program.mains[i].code, node(K::Void, VOID, Default::default()));
        left += shorten(&mut code, &mut |e| match &e.k {
            K::Drop(place) => only_frees(program, sources, &mut works, place.ty),
            K::Free(_) => true,
            _ => false,
        });
        program.mains[i].code = code;
    }
    left
}

/// Whether nobody notices when a value of this type goes away.
fn only_frees(program: &Program, sources: &Sources, works: &mut Works, ty: Ty) -> bool {
    let (mut next, mut seen) = (vec![ty], Set::default());
    while let Some(ty) = next.pop() {
        if !program.shapes.needs_drop(ty) || !seen.insert(ty) {
            continue;
        }
        match program.types.kind(ty) {
            // They free their memory, and drop what is in there.
            T::Struct(ARRAY | MAP | STRING, args) => {
                next.extend(args);
                continue;
            }
            // Nobody knows what a kept function took with it.
            T::Function(..) => return false,
            _ => {}
        }
        // What the value itself changes in its `drop` is gone with it.
        if program.shapes.drops.get(&ty).is_some_and(|id| works.of(program, sources, *id) & LOUD & !CHANGES != 0) {
            return false;
        }
        next.extend(program.shapes.fields.get(&ty).into_iter().flat_map(|fields| fields.iter().map(|(_, field)| *field)));
    }
    true
}

/// Takes what is `quiet` away from the end of `e`. Whatever else is there last can be a block that ends in the same way.
fn shorten(e: &mut E, quiet: &mut dyn FnMut(&E) -> bool) -> usize {
    match &mut e.k {
        K::Block(code) => {
            let mut left = 0;
            while let Some(last) = code.last_mut() {
                if last.ty != VOID {
                    break;
                }
                if quiet(last) {
                    left += 1;
                } else if !matches!(last.k, K::Void) {
                    left += shorten(last, quiet);
                    // What is empty now had nothing but that.
                    if !matches!(&last.k, K::Block(code) if code.is_empty()) {
                        break;
                    }
                }
                code.pop();
            }
            left
        }
        K::If(_, then, otherwise) if e.ty == VOID => shorten(then, quiet) + shorten(otherwise, quiet),
        _ => 0,
    }
}
