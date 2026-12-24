//! Goes through the states that TLC reports with the functions of the model itself. That says with which arguments each was
//! called, and which line changed what. If it comes to another state than TLC, the translation is wrong.
use crate::machine::{Called, Change, Machine, Part, Stop};
use crate::model::{Action, Model};
use crate::spec::{Property, Spec};
use crate::value::{target, Reader, Shown, Value};
use amy_checker::Program;
use amy_common::source::{Sources, Span};
use amy_hir::types::{Ty, I64, T, TUPLE};

pub struct Step {
    pub action: usize,
    pub args: Vec<Value>,
    /// What the variables are after it.
    pub state: Vec<Value>,
    /// What changed each of them.
    pub changes: Vec<Vec<Change>>,
    /// The number of the place, where that is, and what it says.
    pub panicked: Option<(usize, Span, String)>,
}

/// A value inside of a variable that a step changed.
pub struct Difference {
    pub name: String,
    pub before: String,
    pub after: String,
    pub span: Option<Span>,
}

pub struct Tracer<'a> {
    pub program: &'a Program,
    pub sources: &'a Sources,
    pub model: &'a Model,
    pub spec: &'a Spec,
}

impl Tracer<'_> {
    /// What the variables are in a state that TLC printed, and the number of the panic.
    fn state(&self, text: &str) -> Option<(Vec<Value>, i128)> {
        let mut reader = Reader { program: self.program, text };
        let mut state = vec![Value::Void; self.model.state.len()];
        let mut panic = 0;
        while !reader.text.trim().is_empty() {
            let _ = reader.eat("/\\");
            let name = reader.name()?;
            reader.eat("=")?;
            match self.spec.variables.iter().position(|known| known == name) {
                Some(i) => state[i] = reader.value(self.model.state[i].ty)?,
                None => if let Value::Int(n) = reader.value(I64)? { panic = n },
            }
        }
        (!state.contains(&Value::Void)).then_some((state, panic))
    }

    /// The steps from the start to the last of these states.
    pub fn steps(&self, states: &[(String, String)]) -> Result<Vec<Step>, String> {
        let wrong = |i: usize| disagree(&format!("step {i}"));
        let mut state = self.model.start();
        let mut steps = Vec::new();
        for (i, (operator, text)) in states.iter().enumerate() {
            let (found, panic) = self.state(text).ok_or_else(|| wrong(i))?;
            if i == 0 {
                if found != state || panic != 0 {
                    return Err(wrong(0));
                }
                continue;
            }
            let action = self.spec.actions.iter().position(|name| name == operator).ok_or_else(|| wrong(i))?;
            let step = self.step(action, &state, &found, panic).ok_or_else(|| wrong(i))?;
            state = found;
            steps.push(step);
        }
        Ok(steps)
    }

    /// Whether something really does not hold after these steps.
    pub fn confirm(&self, property: Property, steps: &[Step]) -> Result<(), String> {
        let state = steps.last().map_or_else(|| self.model.start(), |step| step.state.clone());
        let mut machine = Machine::new(self.program, self.sources);
        let mut call = |function: usize, uses: &[usize], args: &[Value]| {
            machine.call(function, uses.iter().map(|i| state[*i].clone()).chain(args.iter().cloned()).collect())
        };
        let fails = match property {
            Property::Rule(i) => {
                let rule = &self.model.rules[i];
                !matches!(call(rule.function, &rule.uses, &[]), Ok(Called { value: Value::Bool(true), .. }))
            }
            Property::Done => self.model.done.as_ref().is_some_and(|done| call(done.function, &done.uses, &[]).is_err()),
            Property::NoPanic => steps.last().is_some_and(|step| step.panicked.is_some()),
            Property::NoDeadlock => self.model.actions.iter().all(|action| {
                (0..action.calls()).all(|number| match call(action.function, &action.uses, &action.args(number)) {
                    Ok(called) => action.uses.iter().zip(&called.args).all(|(i, after)| *after == state[*i]),
                    Err(_) => false,
                })
            }),
        };
        if fails { Ok(()) } else { Err(disagree("what does not hold")) }
    }

    /// Finds the arguments with which an action leads from one state to another.
    fn step(&self, action: usize, before: &[Value], after: &[Value], panic: i128) -> Option<Step> {
        let Action { function, uses, .. } = &self.model.actions[action];
        let mut machine = Machine::new(self.program, self.sources);
        (0..self.model.actions[action].calls()).find_map(|number| {
            let args = self.model.actions[action].args(number);
            let passed = uses.iter().map(|i| before[*i].clone()).chain(args.iter().cloned()).collect();
            let mut step = Step { action, args, state: before.to_vec(), changes: vec![Vec::new(); before.len()], panicked: None };
            match machine.call(*function, passed) {
                Ok(called) if panic == 0 => {
                    for ((i, value), changes) in uses.iter().zip(called.args).zip(called.changes) {
                        (step.state[*i], step.changes[*i]) = (value, changes);
                    }
                    (step.state == after).then_some(step)
                }
                Err(stop) => match *stop {
                    Stop::Panic(span, what) if panic > 0 && after == before && self.spec.sites[panic as usize - 1].what == what => {
                        step.panicked = Some((panic as usize, span, what));
                        Some(step)
                    }
                    _ => None,
                },
                Ok(_) => None,
            }
        })
    }

    /// What a step changed, value by value.
    pub fn differences(&self, before: &[Value], step: &Step, shown: &Shown) -> Vec<Difference> {
        let mut found = Vec::new();
        for (i, variable) in self.model.state.iter().enumerate() {
            let mut places = Vec::new();
            compare(&before[i], &step.state[i], &mut Vec::new(), &mut places);
            for (path, before, after) in places {
                let (name, ty) = self.name(variable.name.text(), variable.ty, &path);
                // The last change of it, of all that it is in, or of a part of it.
                let change = step.changes[i].iter().rev().find(|change| change.path.iter().zip(&path).all(|(a, b)| a == b));
                found.push(Difference { name, before: shown.show(before, ty), after: shown.show(after, ty), span: change.map(|change| change.span) });
            }
        }
        found
    }

    /// How Amy writes a place in a variable, and its type.
    fn name(&self, variable: &str, ty: Ty, path: &[Part]) -> (String, Ty) {
        let types = &self.program.types;
        path.iter().fold((variable.to_string(), ty), |(name, ty), part| {
            let ty = target(self.program, types.payload(target(self.program, ty)));
            match (part, types.kind(ty)) {
                (Part::Field(i), T::Struct(TUPLE, types)) => (format!("{name}[{i}]"), types[*i]),
                (Part::Field(i), _) => {
                    let (field, ty) = self.program.shapes.fields[&ty][*i];
                    (format!("{name}.{field}"), ty)
                }
                (Part::Item(i), T::Struct(_, args)) => (format!("{name}[{i}]"), args[0]),
                (Part::Item(_), _) => unreachable!("only arrays have items"),
            }
        })
    }

    /// The call that a step is, as Amy writes it.
    pub fn call(&self, step: &Step, shown: &Shown) -> String {
        let action = &self.model.actions[step.action];
        let args: Vec<String> = step.args.iter().zip(&action.params).map(|(value, param)| shown.show(value, param.ty)).collect();
        format!("{}({})", action.name, args.join(", "))
    }
}

fn disagree(on: &str) -> String {
    format!("Amy and TLC do not agree on {on}, so nothing that TLC says counts\nthis is a mistake in `amy tla`: https://github.com/gkio/amy-lang/issues")
}

/// Finds the smallest parts that differ.
fn compare<'v>(before: &'v Value, after: &'v Value, path: &mut Vec<Part>, found: &mut Vec<(Vec<Part>, &'v Value, &'v Value)>) {
    let mut each = |a: &'v [Value], b: &'v [Value], part: fn(usize) -> Part| {
        for (i, (a, b)) in a.iter().zip(b).enumerate() {
            path.push(part(i));
            compare(a, b, path, found);
            path.pop();
        }
    };
    match (before, after) {
        (Value::Struct(a), Value::Struct(b)) => each(a, b, Part::Field),
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => each(a, b, Part::Item),
        _ if before != after => found.push((path.clone(), before, after)),
        _ => {}
    }
}
