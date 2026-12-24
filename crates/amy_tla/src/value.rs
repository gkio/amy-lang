//! Values of a model, and how Amy and TLA+ write them.
use amy_ast::intern::{Name, Set};
use amy_checker::Program;
use amy_hir::types::{Ty, ARRAY, T, TUPLE};

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Void,
    /// Also a member of an enum.
    Int(i128),
    Bool(bool),
    Null,
    /// The fields in the order of their declaration.
    Struct(Vec<Value>),
    Array(Vec<Value>),
}

/// The constant that stands for `null`.
pub const NULL: &str = "Null";

/// Words that cannot name anything in TLA+, and operators of the modules that every specification here extends.
const RESERVED: &str = "ACTION ASSUME ASSUMPTION AXIOM BY CASE CHOOSE CONSTANT CONSTANTS COROLLARY DEF DEFINE DEFS DOMAIN ELSE ENABLED EXCEPT \
    EXTENDS HAVE HIDE IF IN INSTANCE LAMBDA LEMMA LET LOCAL MODULE NEW OBVIOUS OMITTED ONLY OTHER PICK PROOF PROPOSITION PROVE QED RECURSIVE \
    STATE SUBSET SUFFICES TAKE TEMPORAL THEN THEOREM UNCHANGED UNION USE VARIABLE VARIABLES WITH WITNESS TRUE FALSE BOOLEAN STRING \
    Nat Int Seq Len Append Head Tail SubSeq SelectSeq Print PrintT Assert JavaTime TLCGet TLCSet TLCEval Permutations SortSeq \
    RandomElement Any ToString";

/// A name that TLA+ accepts, as similar as possible.
pub fn identifier(name: &str) -> String {
    let mut found: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if found.starts_with("WF_") || found.starts_with("SF_") || !found.contains(|c: char| c.is_ascii_alphabetic()) {
        found.insert(0, 'x');
    }
    if RESERVED.split_whitespace().any(|word| word == found) {
        found.push('_');
    }
    found
}

/// The name of field `i` in a record that stands for a struct of type `ty`.
pub fn field(program: &Program, ty: Ty, i: usize) -> String {
    let fields = &program.shapes.fields[&ty];
    let name = |i: usize| identifier(fields[i].0.text());
    // `a$` and `a_` look the same.
    if (0..i).any(|j| name(j) == name(i)) { format!("{}_{i}", name(i)) } else { name(i) }
}

/// What a borrow stands for, or the type itself.
pub fn target(program: &Program, ty: Ty) -> Ty {
    match *program.types.kind(ty) {
        T::Ref(inner) | T::Mut(inner) => inner,
        _ => ty,
    }
}

/// The type of the items, if `ty` is an array.
pub fn item(program: &Program, ty: Ty) -> Option<Ty> {
    if let T::Struct(ARRAY, args) = program.types.kind(ty) { Some(args[0]) } else { None }
}

/// Why a model cannot have values of this type.
pub fn unsupported(program: &Program, ty: Ty) -> Option<&'static str> {
    fn find(program: &Program, ty: Ty, inside: &mut Set<Ty>) -> Option<&'static str> {
        match program.types.kind(ty) {
            T::Void | T::Never | T::Null | T::Bool | T::Int { .. } | T::Enum(_) => None,
            T::Ref(inner) => find(program, *inner, inside),
            T::Mut(_) => Some("a place that is kept to be changed later"),
            T::Fixed(..) => Some("an array of a fixed length"),
            T::Option(inner) if program.types.nullable(target(program, *inner)).is_some() => Some("a value that can be `null` in two ways"),
            T::Option(inner) => find(program, *inner, inside),
            T::Float(_) => Some("a number with a fraction"),
            T::Ptr(_) => Some("a pointer"),
            T::Union(..) => Some("a value of one of several types"),
            T::Closure(..) | T::ForC(..) | T::Function(..) => Some("a function that is passed or kept"),
            T::Var(_) => Some("a value whose type nobody knows"),
            T::Struct(ARRAY, args) => find(program, args[0], inside),
            T::Struct(amy_hir::types::STRING, _) => Some("text"),
            T::Struct(amy_hir::types::MAP, _) => Some("a `Map`"),
            T::Struct(..) if program.shapes.drops.contains_key(&ty) => Some("a struct with a `drop` method"),
            T::Struct(..) if !inside.insert(ty) => Some("a struct that contains itself"),
            T::Struct(..) => {
                let found = program.shapes.fields[&ty].iter().find_map(|(_, field)| find(program, *field, inside));
                inside.remove(&ty);
                found
            }
        }
    }
    find(program, target(program, ty), &mut Set::default())
}

/// TLC computes with 32 bits and says so when that is not enough.
pub const LARGEST: i128 = i32::MAX as i128;

/// Whether TLC can have all numbers in this value.
pub fn is_small(value: &Value) -> bool {
    match value {
        Value::Int(n) => n.abs() <= LARGEST,
        Value::Struct(parts) | Value::Array(parts) => parts.iter().all(is_small),
        Value::Void | Value::Bool(_) | Value::Null => true,
    }
}

/// The names of the members of all enums, by the numbers of the enums.
pub type Members = Vec<Vec<Name>>;

/// Writes values as Amy does.
pub struct Shown<'a> {
    pub program: &'a Program,
    pub members: &'a Members,
}

impl Shown<'_> {
    pub fn show(&self, value: &Value, ty: Ty) -> String {
        let ty = target(self.program, self.program.types.payload(target(self.program, ty)));
        match (value, self.program.types.kind(ty)) {
            (Value::Int(n), T::Enum(id)) => match self.members[*id].get(*n as usize) {
                Some(member) => format!("{}.{member}", self.program.enums[*id]),
                None => n.to_string(),
            },
            (Value::Int(n), _) => n.to_string(),
            (Value::Bool(b), _) => b.to_string(),
            (Value::Null, _) => "null".into(),
            (Value::Void, _) => String::new(),
            (Value::Array(items), T::Struct(ARRAY, args)) => {
                format!("[{}]", items.iter().map(|item| self.show(item, args[0])).collect::<Vec<_>>().join(", "))
            }
            (Value::Struct(values), T::Struct(TUPLE, types)) => {
                format!("[{}]", values.iter().zip(types.iter()).map(|(value, ty)| self.show(value, *ty)).collect::<Vec<_>>().join(", "))
            }
            (Value::Struct(values), _) => {
                let fields = values.iter().zip(self.program.shapes.fields[&ty].iter());
                format!("{{ {} }}", fields.map(|(value, (name, ty))| format!("{name}: {}", self.show(value, *ty))).collect::<Vec<_>>().join(", "))
            }
            (Value::Array(_), _) => unreachable!("only arrays have items"),
        }
    }
}

/// Writes a value as TLA+ does.
pub fn to_tla(program: &Program, value: &Value, ty: Ty) -> String {
    let ty = target(program, program.types.payload(target(program, ty)));
    match value {
        Value::Void => String::new(),
        Value::Int(n) => n.to_string(),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Value::Null => NULL.into(),
        Value::Array(items) => {
            let of = item(program, ty).expect("only arrays have items");
            format!("<<{}>>", items.iter().map(|item| to_tla(program, item, of)).collect::<Vec<_>>().join(", "))
        }
        Value::Struct(values) => {
            let fields = &program.shapes.fields[&ty];
            let parts = values.iter().enumerate().map(|(i, value)| format!("{} |-> {}", field(program, ty, i), to_tla(program, value, fields[i].1)));
            format!("[{}]", parts.collect::<Vec<_>>().join(", "))
        }
    }
}

/// Reads the values that TLC prints.
pub struct Reader<'a> {
    pub program: &'a Program,
    pub text: &'a str,
}

impl<'a> Reader<'a> {
    pub fn eat(&mut self, sign: &str) -> Option<()> {
        self.text = self.text.trim_start().strip_prefix(sign)?;
        Some(())
    }

    pub fn name(&mut self) -> Option<&'a str> {
        let text = self.text.trim_start();
        let end = text.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(text.len());
        let (name, rest) = text.split_at(end);
        self.text = rest;
        (!name.is_empty()).then_some(name)
    }

    pub fn value(&mut self, ty: Ty) -> Option<Value> {
        let ty = target(self.program, ty);
        if let Some(inner) = self.program.types.nullable(ty) {
            return if self.eat(NULL).is_some() { Some(Value::Null) } else { self.value(inner) };
        }
        if let Some(item) = item(self.program, ty) {
            self.eat("<<")?;
            let mut items = Vec::new();
            while self.eat(">>").is_none() {
                if !items.is_empty() {
                    self.eat(",")?;
                }
                items.push(self.value(item)?);
            }
            return Some(Value::Array(items));
        }
        match self.program.types.kind(ty) {
            T::Bool => Some(Value::Bool(self.name()? == "TRUE")),
            T::Struct(..) => {
                let fields = self.program.shapes.fields[&ty].clone();
                let names: Vec<String> = (0..fields.len()).map(|i| field(self.program, ty, i)).collect();
                let mut values = vec![Value::Void; fields.len()];
                self.eat("[")?;
                for at in 0..fields.len() {
                    if at > 0 {
                        self.eat(",")?;
                    }
                    let name = self.name()?;
                    let i = names.iter().position(|known| known == name)?;
                    self.eat("|->")?;
                    values[i] = self.value(fields[i].1)?;
                }
                self.eat("]")?;
                Some(Value::Struct(values))
            }
            _ => {
                let negative = self.eat("-").is_some();
                let digits: i128 = self.name()?.parse().ok()?;
                Some(Value::Int(if negative { -digits } else { digits }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit_tla() {
        for (name, expected) in [("stock", "stock"), ("a$b", "a_b"), ("_", "x_"), ("WF_x", "xWF_x"), ("Len", "Len_"), ("(hidden)", "_hidden_")] {
            assert_eq!(identifier(name), expected);
        }
    }
}
