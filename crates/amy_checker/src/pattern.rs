//! Patterns in a `case`, which look into a value: `case Circle { radius } if (radius > 3):`.
//!
//! A pattern becomes conditions on parts of the value, in the order in which they are written, and names for other parts,
//! which borrow like a `const`. The value itself is made once, before the first `case`.
//!
//! Whether something is forgotten is found out as in "Warnings for pattern matching" by Luc Maranget, which Rust and
//! OCaml use as well: the cases are the rows of a table, and a column is replaced by those for its parts until nothing is
//! left to look into. A `case` with a condition can always fail to fit, so it does not count. One with a number or a text
//! only leaves nothing of that.
use super::body::both;
use super::follow::Spot;
use super::{node, Checker, Item, Known};
use amy_ast::*;
use amy_hir::{E, K, L};
use amy_ast::intern::Name;
use amy_common::pool::Id;
use amy_common::source::{err, Res, Span};
use amy_hir::types::{Ty, ARRAY, BOOL, I64, NULL, T, TUPLE, VOID};

/// How many tables may be looked at for one `switch`. The number can double with every column.
const MOST_TABLES: usize = 20_000;

/// What a pattern asks of a value.
#[derive(Clone, PartialEq)]
pub(super) enum Shape {
    Any,
    /// One of the things that a value can be, by its number in `Known`, and what is asked of that.
    Tag(usize, Box<Shape>),
    /// Something of every part of a struct or a tuple.
    Parts(Vec<Shape>),
    /// To be a certain number or text, if it is known here. These are too many to list.
    Value(Option<Plain>),
}

#[derive(Clone, PartialEq)]
pub(super) enum Plain {
    Int(i128),
    Float(f64),
    Text(Name),
}

impl Shape {
    /// Whether every value of its type fits.
    pub fn fits_all(&self) -> bool {
        match self {
            Shape::Any => true,
            Shape::Parts(parts) => parts.iter().all(Shape::fits_all),
            _ => false,
        }
    }
}

/// What a pattern turned into.
#[derive(Default)]
pub(super) struct Fit {
    /// All of them have to hold, and each only makes sense if those before it do.
    pub tests: Vec<E>,
    /// Names, and the parts they stand for.
    pub names: Vec<(Id<Expr>, E)>,
}

impl Checker<'_> {
    /// Whether cases have to be looked at together to tell what is left.
    pub(super) fn looks_inside(&mut self, case: &Case, subject: Ty) -> bool {
        if self.types.is_union(self.present(subject)) && self.is_value(&case.label) {
            return true;
        }
        let has_parts = matches!(self.types.kind(self.present(subject)), T::Struct(TUPLE, _) | T::Fixed(..));
        case.guard.is_some() || matches!(case.label, Label::Of(..) | Label::Object(..) | Label::Tuple(..)) || has_parts && self.is_tuple(&case.label)
    }

    /// Checks a case for the value of the local `l`: whether it fits, what is known then and otherwise, and the parts that
    /// it names. `rows` are those before it that leave something to later ones.
    pub(super) fn case(&mut self, l: L, case: &Case, rows: &mut Vec<Shape>, names: &mut Vec<(Id<Expr>, E)>) -> Res<(E, Known, Known)> {
        let Case { label, guard, span } = *case;
        let (mut fit, whole) = (Fit::default(), self.place_of(l, span));
        let ty = whole.ty;
        let shape = self.fit(whole, &label, false, &mut fit)?;
        if self.left_out(rows, ty, &shape, span)?.is_none() {
            self.mistake(span, "this cannot be the case any more, so it never runs")?;
        }
        let known = self.f.known.clone();
        let (mut yes, mut no) = match &shape {
            Shape::Tag(tag, inner) => {
                let (yes, no) = self.split(Spot::of(l), ty, *tag);
                (yes, if inner.fits_all() && guard.is_none() { no } else { known.clone() })
            }
            _ => (known.clone(), known.clone()),
        };
        let mut tests = fit.tests;
        if let Shape::Tag(tag, _) = &shape {
            // The first test is for the tag, which nobody has to ask for if no other one is left.
            let ruled_out = self.excluded(Spot::of(l));
            if self.tags(ty).all(|other| other == *tag || ruled_out.contains(&other)) {
                tests.remove(0);
            }
        }
        if let Some(guard) = guard {
            self.f.known = yes;
            let (condition, holds, fails) = self.scoped(|c| {
                let code = c.name_parts(&fit.names)?;
                let (e, yes, no) = c.test(guard)?;
                Ok((if code.is_empty() { e } else { node(K::Seq(code, e.into()), BOOL, span) }, yes, no))
            })?;
            self.f.known = known;
            (yes, no) = (holds, both(&no, &fails));
            tests.push(condition);
        } else {
            rows.push(shape);
        }
        if tests.iter().any(|test| Self::changes_local(test, l)) {
            self.mistake(span, "this would change the value that the `switch` is looking at")?;
        }
        let and = |rest: E, test: E| node(K::If(test.into(), rest.into(), node(K::Bool(false), BOOL, span).into()), BOOL, span);
        let test = tests.into_iter().rev().reduce(and);
        names.extend(fit.names);
        Ok((test.unwrap_or_else(|| node(K::Bool(true), BOOL, span)), yes, no))
    }

    /// The same condition, which gives the variable `which` the number `i` where it holds.
    pub(super) fn noted(&self, test: E, which: &E, i: usize) -> E {
        let span = test.span;
        let [yes, no] = [true, false].map(|b| node(K::Bool(b), BOOL, span));
        let note = node(K::Assign(which.clone().into(), node(K::Int(i as i128), I64, span).into()), VOID, span);
        node(K::If(test.into(), node(K::Seq(vec![note], yes.into()), BOOL, span).into(), no.into()), BOOL, span)
    }

    /// The names for the code that these cases share, from those that each of them has. A name stands for its part in the case
    /// that fits, whose number is in the variable `which`, as after `const name = which == 0 ? a : b`.
    pub(super) fn shared_names(&mut self, cases: &[Case], names: &[Vec<(Id<Expr>, E)>], which: Option<&E>) -> Res<Vec<(Id<Expr>, E)>> {
        let first = &names[0];
        if names.len() == 1 {
            return Ok(first.clone());
        }
        for parts in names {
            for (at, (id, _)) in parts.iter().enumerate() {
                let (name, span) = self.declared(*id);
                if parts[..at].iter().any(|(other, _)| self.declared(*other).0 == name) {
                    self.mistake(span, format!("`{name}` is already defined"))?;
                }
                for (case, others) in cases.iter().zip(names) {
                    if !others.iter().any(|(other, _)| self.declared(*other).0 == name) {
                        self.mistake(case.span, format!("this `case` shares its code with one that names `{name}`, so it has to name that too"))?;
                        return Ok(first.clone());
                    }
                }
            }
        }
        let Some(which) = which else { return Ok(Vec::new()) };
        first.iter().map(|(id, place)| {
            let name = self.declared(*id).0;
            let mut shared = None;
            for (i, parts) in names.iter().enumerate().rev() {
                let (other, part) = parts.iter().find(|(other, _)| self.declared(*other).0 == name).expect("each has it");
                let (ty, found) = (self.types.resolve(place.ty), self.types.resolve(part.ty));
                let at = self.declared(*other).1;
                if ty != found {
                    self.mistake(at, format!("`{name}` is {} here, and {} in the first `case` that shares this code; give each its own code", self.show(found), self.show(ty)))?;
                    return Ok((*id, place.clone()));
                }
                shared = Some(match shared {
                    None => part.clone(),
                    Some(others) => {
                        let is = node(K::Bin(BinOp::Eq, which.clone().into(), node(K::Int(i as i128), I64, at).into()), BOOL, at);
                        node(K::If(is.into(), part.clone().into(), Box::new(others)), ty, at)
                    }
                });
            }
            Ok((*id, shared.expect("there are several")))
        }).collect()
    }

    /// Declares the names in a pattern that fits.
    pub(super) fn name_parts(&mut self, names: &[(Id<Expr>, E)]) -> Res<Vec<E>> {
        let outer = self.f.visible.len();
        let declare = |(name, place): &(Id<Expr>, E)| {
            let ty = self.types.resolve(place.ty);
            self.binding(Bind::Const, *name, ty, place.clone(), self.ast().exprs[*name].span)
        };
        let code = names.iter().map(declare).collect::<Res<_>>()?;
        self.require_new(outer, outer)?;
        Ok(code)
    }

    /// Takes a pattern apart for the value at `place`. `inner` tells whether a name alone can be a new one.
    pub(super) fn fit(&mut self, place: E, label: &Label, inner: bool, fit: &mut Fit) -> Res<Shape> {
        if self.is_tuple(label) && self.types.nullable(place.ty).is_some() && matches!(self.types.kind(self.present(place.ty)), T::Struct(TUPLE, _) | T::Fixed(..)) {
            fit.tests.push(self.has_tag(place.clone(), 1, place.span)?);
            let tuple = self.member(place, 0)?;
            return Ok(Shape::Tag(1, self.fit(tuple, label, inner, fit)?.into()));
        }
        match *label {
            Label::Name(name) => self.fit_name(place, name, fit),
            Label::Value(id) if inner && self.is_new_name(id)? => self.fit_name(place, id, fit),
            Label::Value(id) if let Expr { kind: ExprKind::Array(items), span } = self.ast().exprs[id]
                && !matches!(self.types.kind(place.ty), T::Struct(ARRAY, _)) =>
            {
                let parts: Vec<_> = items.ids().map(Label::Value).collect();
                self.fit_parts(place, &parts, span, fit)
            }
            Label::Tuple(parts, span) => {
                let parts: Vec<_> = self.ast().parts[parts].iter().map(|part| part.label).collect();
                self.fit_parts(place, &parts, span, fit)
            }
            Label::Object(_, span) if self.types.is_choice(place.ty) => {
                let tags: Vec<_> = self.tags(place.ty).collect();
                err(span, format!("this is {}; say which one, as in `Name {{ ... }}`", self.tag_names(place.ty, &tags)?.join(" or ")))
            }
            Label::Object(parts, span) => {
                self.require_one(&place)?;
                let fields = self.fields(place.ty)?;
                let mut shapes = vec![Shape::Any; fields.len()];
                for Part { name, label, span: at } in &self.ast().parts[parts] {
                    let part = self.field(place.clone(), *name, *at)?;
                    let i = fields.iter().position(|(field, _)| field == name).ok_or(()).or_else(|()| err(span, "only fields can be looked at here"))?;
                    if shapes[i] != Shape::Any {
                        return err(*at, format!("this pattern asks for `{name}` twice"));
                    }
                    shapes[i] = self.fit(part, label, true, fit)?;
                }
                Ok(Shape::Parts(shapes))
            }
            Label::Of(written, parts, span) => {
                let ty = self.ty(self.ast().types[written])?;
                if ty == place.ty {
                    return self.fit(place, &Label::Object(parts, span), true, fit);
                }
                let at = self.ast().types[written].span;
                let tag = self.type_tag(place.ty, self.ast().types[written])?;
                fit.tests.push(self.has_tag(place.clone(), tag, at)?);
                let mut member = place;
                if self.types.nullable(member.ty).is_some() {
                    member = self.member(member, 0)?;
                }
                if self.types.is_union(member.ty) {
                    member = self.member(member, tag - 1)?;
                }
                let inside = self.fit(member, &Label::Object(parts, span), true, fit)?;
                Ok(Shape::Tag(tag, inside.into()))
            }
            Label::Value(id) if self.types.is_union(self.present(place.ty)) && self.is_value(label) => {
                // The value is one of a member, so the others are not looked at.
                let value = self.expr(id, Some(place.ty))?;
                let (at, union) = (value.span, self.present(place.ty));
                let Some(i) = self.fields(union)?.iter().position(|(_, member)| *member == value.ty) else {
                    fit.tests.push(self.operate(BinOp::Eq, place, value, at)?);
                    return Ok(Shape::Value(None));
                };
                fit.tests.push(self.has_tag(place.clone(), i + 1, at)?);
                let whole = if self.types.nullable(place.ty).is_some() { self.member(place, 0)? } else { place };
                let member = self.member(whole, i)?;
                let shape = self.shape_of(&value);
                fit.tests.push(self.operate(BinOp::Eq, member, value, at)?);
                Ok(Shape::Tag(i + 1, shape.into()))
            }
            Label::Type(_) | Label::Value(_) => {
                let (shape, test, _) = self.simple(place.clone(), place, label)?;
                fit.tests.push(test);
                Ok(shape)
            }
        }
    }

    /// Whether a label is a value other than `null`, not a type.
    fn is_value(&mut self, label: &Label) -> bool {
        matches!(label, Label::Value(id) if !matches!(self.ast().exprs[*id].kind, ExprKind::Null)) && self.label_type(label).is_none()
    }

    fn fit_name(&mut self, place: E, name: Id<Expr>, fit: &mut Fit) -> Res<Shape> {
        if self.declared(name).0.text() != "_" {
            fit.names.push((name, place));
        }
        Ok(Shape::Any)
    }

    fn fit_parts(&mut self, place: E, parts: &[Label], span: Span, fit: &mut Fit) -> Res<Shape> {
        let has = self.count_parts(place.ty, span)?;
        if parts.len() != has {
            return err(span, format!("{} has {has} parts, not {}", self.show(place.ty), parts.len()));
        }
        let shapes = parts.iter().enumerate().map(|(i, label)| {
            let part = self.part_of(place.clone(), i, span)?;
            self.fit(part, label, true, fit)
        });
        Ok(Shape::Parts(shapes.collect::<Res<_>>()?))
    }

    /// Whether an expression within a pattern is a name that nothing with a fixed meaning has. Constants keep theirs.
    fn is_new_name(&mut self, id: Id<Expr>) -> Res<bool> {
        let Expr { kind: ExprKind::Ident(name), span } = self.ast().exprs[id] else { return Ok(false) };
        if self.label_type(&Label::Value(id)).is_some() || matches!(self.lookup(name), Some(Item::Const(_))) {
            return Ok(false);
        }
        if name.text().starts_with(|first: char| first.is_ascii_uppercase()) {
            return err(span, format!("`{name}` is not defined; a new name for this part starts with a small letter"));
        }
        Ok(true)
    }

    /// Whether `e` changes something in the local `l`.
    pub(super) fn changes_local(e: &E, l: L) -> bool {
        fn root(place: &E) -> Option<L> {
            match &place.k {
                K::Local(l) => Some(*l),
                K::Field(base, _) | K::Index(base, _) | K::Member(base, _) | K::Deref(base) => root(base),
                _ => None,
            }
        }
        if let K::Borrow(place, true) | K::Assign(place, _) | K::OpAssign(_, place, _) = &e.k
            && root(place) == Some(l)
        {
            return true;
        }
        let mut found = false;
        e.each(&mut |child| found = found || Self::changes_local(child, l));
        found
    }

    /// A value of type `t` that none of the `rows` fits, but `wanted` does, as a program would write it.
    pub(super) fn left_out(&mut self, rows: &[Shape], t: Ty, wanted: &Shape, span: Span) -> Res<Option<String>> {
        let rows: Vec<Vec<Shape>> = rows.iter().map(|row| vec![row.clone()]).collect();
        let mut tables = 0;
        let found = self.gap(rows, &[t], vec![wanted.clone()], &mut tables)?;
        if tables > MOST_TABLES {
            return err(span, "this `switch` has too many cases to tell whether one is missing; look at fewer parts at once");
        }
        Ok(found.map(|mut parts| parts.remove(0)))
    }

    /// The same for several values at once: `rows` and `wanted` ask something of each. Returns one text for each.
    fn gap(&mut self, rows: Vec<Vec<Shape>>, types: &[Ty], wanted: Vec<Shape>, tables: &mut usize) -> Res<Option<Vec<String>>> {
        *tables += 1;
        let Some((&t, types_after)) = types.split_first() else { return Ok(rows.is_empty().then(Vec::new)) };
        if *tables > MOST_TABLES {
            return Ok(None);
        }
        // What is asked of the first value where it is one with the number `tag`.
        let inside = |row: &[Shape], tag: usize| -> Option<Vec<Shape>> {
            let first = match &row[0] {
                Shape::Tag(other, _) if *other != tag => return None,
                Shape::Tag(_, inner) => (**inner).clone(),
                other => other.clone(),
            };
            Some([&[first], &row[1..]].concat())
        };
        let has = |sort: fn(&Shape) -> bool| rows.iter().chain([&wanted]).any(|row| sort(&row[0]));
        if has(|shape| matches!(shape, Shape::Tag(..))) {
            for tag in self.tags(t) {
                let Some(wanted) = inside(&wanted, tag) else { continue };
                let rows = rows.iter().filter_map(|row| inside(row, tag)).collect();
                let types = [&[self.tagged(t, tag)?], types_after].concat();
                if let Some(mut found) = self.gap(rows, &types, wanted, tables)? {
                    let name = self.tag_names(t, &[tag])?.remove(0);
                    // `C.B` says of which enum it is.
                    let says_all = matches!(self.types.kind(types[0]), T::Enum(_) | T::Bool);
                    found[0] = if found[0] == "_" { name } else if says_all { std::mem::take(&mut found[0]) } else { format!("{name} {}", found[0]) };
                    return Ok(Some(found));
                }
            }
            return Ok(None);
        }
        if has(|shape| matches!(shape, Shape::Parts(_))) {
            let is_tuple = !matches!(self.types.kind(t), T::Struct(id, _) if *id != TUPLE);
            let fields: Vec<(Name, Ty)> = match *self.types.kind(t) {
                T::Fixed(item, length) => vec![(Name::new(""), item); length as usize],
                _ => self.fields(t)?.to_vec(),
            };
            let spread = |row: &Vec<Shape>| match &row[0] {
                Shape::Parts(parts) => [&parts[..], &row[1..]].concat(),
                _ => [&vec![Shape::Any; fields.len()][..], &row[1..]].concat(),
            };
            // One that is compared with the whole says nothing about its parts.
            let rows: Vec<_> = rows.into_iter().filter(|row| !matches!(row[0], Shape::Value(_))).collect();
            let fields_types: Vec<Ty> = fields.iter().map(|(_, ty)| self.types.head(*ty)).collect();
            let types = [&fields_types[..], types_after].concat();
            let Some(mut found) = self.gap(rows.iter().map(spread).collect(), &types, spread(&wanted), tables)? else { return Ok(None) };
            let after = found.split_off(fields.len());
            let first = if found.iter().all(|part| part == "_") {
                "_".into()
            } else if is_tuple {
                format!("[{}]", found.join(", "))
            } else {
                let parts: Vec<_> = fields.iter().zip(&found).filter(|(_, part)| *part != "_").map(|((name, _), part)| format!("{name}: {part}")).collect();
                format!("{{ {} }}", parts.join(", "))
            };
            return Ok(Some([vec![first], after].concat()));
        }
        // Nothing looks into the first value.
        let fits = |row: &Vec<Shape>| match &row[0] {
            Shape::Value(value) => value.is_some() && row[0] == wanted[0],
            _ => true,
        };
        let rows = rows.into_iter().filter(fits).map(|row| row[1..].to_vec()).collect();
        let found = self.gap(rows, types_after, wanted[1..].to_vec(), tables)?;
        Ok(found.map(|found| [vec!["_".to_string()], found].concat()))
    }

    /// The type of a value of type `t` that is what has the number `tag`.
    fn tagged(&mut self, t: Ty, tag: usize) -> Res<Ty> {
        let value = self.present(t);
        Ok(match tag {
            0 => NULL,
            _ if self.types.is_union(value) => self.fields(value)?[tag - 1].1,
            // The members of an enum and the two of `bool` have nothing in them.
            _ if matches!(self.types.kind(value), T::Enum(_) | T::Bool) => NULL,
            _ => value,
        })
    }
}
