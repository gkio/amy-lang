//! What `inspect` in std/log.amy cannot know: the names in a type. Numbers, texts, arrays and maps have methods there.
use super::{node, Checker};
use amy_ast::intern::Name;
use amy_common::source::{Res, Span};
use amy_hir::{E, K, L};
use amy_hir::types::{BOOL, I64, STR, T, TUPLE, VOID};

impl Checker<'_> {
    /// `__parts()` in a method that shows `this` in `to`: the calls that somebody would write for a type like that.
    pub(super) fn parts(&mut self, span: Span) -> Res<E> {
        let [this, to] = ["this", "to"].map(|name| self.local(Name::new(name)).expect("std/log.amy declares them"));
        let text = |text: &'static str| node(K::Str(Name::new(text)), STR, span);
        let number = |n: usize| node(K::Int(n as i128), I64, span);
        let ty = self.place_of(this, span).ty;
        let mut code = Vec::new();
        match self.types.kind(ty).clone() {
            T::Struct(TUPLE, parts) => {
                for (i, part) in parts.iter().enumerate() {
                    code.push(self.write(to, "_next", vec![number(i), text("")], span)?);
                    let value = node(K::Field(self.place_of(this, span).into(), i), *part, span);
                    let to = self.place_of(to, span);
                    code.push(self.call_method(value, "_show", vec![to], span)?);
                }
                code.push(self.write(to, "_close", vec![number(parts.len()), text(""), text("]")], span)?);
                let opened = self.write(to, "_open", vec![text("["), number(parts.len()), text("]")], span)?;
                let (parts, none) = (node(K::Block(code), VOID, span), node(K::Void, VOID, span));
                code = vec![node(K::If(opened.into(), parts.into(), none.into()), VOID, span)];
            }
            T::Struct(id, _) => {
                let fields = self.fields(ty)?;
                // Others may not use these either, and who inspects a value is not known here.
                let shown: Vec<_> = (0..fields.len()).filter(|i| !fields[*i].0.text().starts_with('_')).collect();
                let hidden = node(K::Bool(shown.len() < fields.len()), BOOL, span);
                for (at, i) in shown.iter().enumerate() {
                    let (name, field) = fields[*i];
                    code.push(self.write(to, "_field", vec![number(at), text(name.text())], span)?);
                    let value = node(K::Field(self.place_of(this, span).into(), *i), field, span);
                    let to = self.place_of(to, span);
                    code.push(self.call_method(value, "_show", vec![to], span)?);
                }
                code.push(self.write(to, "_closeStruct", vec![number(shown.len()), hidden], span)?);
                let opened = self.write(to, "_openStruct", vec![text(self.structs[id].decl.name.text())], span)?;
                let (parts, none) = (node(K::Block(code), VOID, span), node(K::Void, VOID, span));
                code = vec![node(K::If(opened.into(), parts.into(), none.into()), VOID, span)];
            }
            // Shown as the one of its types that it is.
            T::Union(..) => {
                for i in 0..self.fields(ty)?.len() {
                    let (member, to) = (self.member(self.place_of(this, span), i)?, self.place_of(to, span));
                    let shown = self.call_method(member, "_show", vec![to], span)?;
                    let is = node(K::IsMember(self.place_of(this, span).into(), i), BOOL, span);
                    code.push(node(K::If(is.into(), shown.into(), node(K::Void, VOID, span).into()), VOID, span));
                }
            }
            T::Enum(id) => {
                let declared = self.enums[id];
                let members: Vec<_> = declared.members.iter().map(|(member, _)| member.text()).collect();
                let value = node(K::Cast(self.place_of(this, span).into()), I64, span);
                code.push(self.write(to, "_member", vec![text(declared.name.text()), text(members.join("\n").leak()), value], span)?);
            }
            T::Ptr(_) => code.push(self.write(to, "_write", vec![text("<pointer>")], span)?),
            T::Function(..) => code.push(self.write(to, "_write", vec![text("<function>")], span)?),
            _ => {
                let to = self.place_of(to, span);
                code.push(self.call_method(self.place_of(this, span), "_number", vec![to], span)?);
            }
        }
        Ok(node(K::Block(code), VOID, span))
    }

    fn write(&mut self, to: L, method: &'static str, args: Vec<E>, span: Span) -> Res<E> {
        self.call_method(self.place_of(to, span), method, args, span)
    }
}
