//! Writes a model as a specification in TLA+, with the configuration that TLC needs.
use crate::model::{Model, Rule};
use crate::tlc::VERSION;
use crate::translate::{apply, indent, unique, Site, Translator};
use crate::value::{to_tla, NULL};
use amy_ast::intern::Set;
use amy_checker::Program;
use amy_common::source::{Res, Sources};

pub const MODULE: &str = "Model";
pub const LIMIT: &str = "WithinLimit";

/// Something that has to hold in every state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Property {
    /// One of the rules of the model.
    Rule(usize),
    /// That `done` gives an answer.
    Done,
    NoPanic,
    NoDeadlock,
}

/// Something that does not hold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Failure {
    /// Never `NoPanic`, which is one failure for each place.
    Of(Property),
    /// Panic at the place with this number, counted from 1.
    Panic(usize),
}

impl Failure {
    /// Whether the search leaves out what comes after such a state. Nothing comes after a panic or a deadlock.
    pub fn hides(self) -> bool {
        !matches!(self, Failure::Panic(_) | Failure::Of(Property::NoDeadlock))
    }
}

pub struct Spec {
    /// What comes before the condition that ends the search, and after it.
    parts: [String; 2],
    has_null: bool,
    /// Everything there is to check, with the names of the operators. TLC knows by itself what a deadlock is, and nothing
    /// is to do for a model without anything that could panic.
    pub properties: Vec<(Property, String)>,
    /// The operators of the actions.
    pub actions: Vec<String>,
    /// The variables of the state, and the one that says where the program panicked, if it can.
    pub variables: Vec<String>,
    pub panic: Option<String>,
    pub sites: Vec<Site>,
}

impl Spec {
    /// Translates a model. TLC gives up after `limit` states.
    pub fn of(program: &Program, sources: &Sources, model: &Model, path: &str, limit: u64) -> Res<Spec> {
        let mut taken: Set<String> = [MODULE, LIMIT, NULL, "vars", "Init", "Next", "Broken", "Done", "Rest", "r"].map(String::from).into_iter().collect();
        let variables: Vec<String> = model.state.iter().map(|variable| unique(&mut taken, variable.name.text())).collect();
        let actions: Vec<String> = model.actions.iter().map(|action| unique(&mut taken, &format!("do_{}", action.name))).collect();
        let can_panic = model.actions.iter().any(|action| model.facts.panics(action.function));
        let panic = can_panic.then(|| unique(&mut taken, "panicked"));
        let mut t = Translator::new(program, sources, &model.facts, taken);

        let mut properties = Vec::new();
        // `Broken` stands between these.
        let (mut rules, mut code) = (Vec::new(), Vec::new());
        let used = |uses: &[usize]| uses.iter().map(|i| variables[*i].clone()).collect::<Vec<_>>();
        let holds = |t: &mut Translator, rule: &Rule| {
            let call = apply(&t.operator(rule.function)?, &used(&rule.uses));
            Ok(if model.facts.panics(rule.function) { format!("LET r == {call} IN r[1] = 0 /\\ r[2]") } else { call })
        };
        for (i, rule) in model.rules.iter().enumerate() {
            let name = t.global(&format!("holds_{}", rule.name));
            rules.push(format!("{name} == {}", holds(&mut t, rule)?));
            properties.push((Property::Rule(i), name));
        }
        if let Some(done) = &model.done {
            rules.push(format!("Done == {}", holds(&mut t, done)?));
            if model.facts.panics(done.function) {
                let name = t.global("holds_done_answers");
                rules.push(format!("{name} == {}[1] = 0", apply(&t.operator(done.function)?, &used(&done.uses))));
                properties.push((Property::Done, name));
            }
        }
        properties.push((Property::NoPanic, if can_panic { t.global("holds_no_panic") } else { String::new() }));
        properties.push((Property::NoDeadlock, String::new()));

        let mut next = Vec::new();
        for (action, operator) in model.actions.iter().zip(&actions) {
            let function = t.operator(action.function)?;
            let params: Vec<String> = action.params.iter().map(|param| t.global(param.name.text())).collect();
            let mut args = used(&action.uses);
            args.extend(params.iter().cloned());
            let (panics, valued, written) = t.result(action.function);
            let written: Vec<&String> = written.iter().filter_map(|i| action.uses.get(*i)).map(|i| &variables[*i]).collect();
            let single = !panics && !valued && written.len() == 1;
            let first = 1 + usize::from(panics) + usize::from(valued);
            let mut steps: Vec<String> = written.iter().enumerate().map(|(i, name)| {
                if single { format!("{name}' = r") } else { format!("{name}' = r[{}]", first + i) }
            }).collect();
            // A call that changes nothing is no step: it could not run. With `\/` TLC would try every part on its own, and
            // come to the same state more than once.
            let all = |end: &str| written.iter().map(|name| format!("{name}{end}")).collect::<Vec<_>>().join(", ");
            steps.push(if written.len() == 1 { format!("{} # {}", all("'"), all("")) } else { format!("<<{}>> # <<{}>>", all("'"), all("")) });
            let others = |changed: &dyn Fn(&String) -> bool| {
                let same: Vec<&str> = variables.iter().chain(&panic).filter(|name| !changed(name)).map(String::as_str).collect();
                (!same.is_empty()).then(|| format!("UNCHANGED <<{}>>", same.join(", ")))
            };
            steps.extend(others(&|name| written.contains(&name)));
            let mut step = steps.join(" /\\ ");
            if let (true, Some(panic)) = (panics, &panic) {
                let same = others(&|name| name == panic).map_or(String::new(), |same| format!(" /\\ {same}"));
                step = format!("IF r[1] = 0 THEN ({step})\nELSE ({panic}' = r[1]{same})");
            }
            let position = sources.position(program.functions[action.function].code.first_span().unwrap_or_default());
            // The only value of a set, because TLC computes that once. With `LET` it takes up to a third longer.
            code.push(format!("\\* {position}\n{} ==\n  ~Broken /\\ \\E r \\in {{{}}} :\n{}", apply(operator, &params), apply(&function, &args), indent(&step)));
            let ranges = params.iter().zip(&action.params).map(|(name, param)| {
                let values: Vec<String> = param.values.iter().map(|value| to_tla(program, value, param.ty)).collect();
                format!("\\E {name} \\in {{{}}} : ", values.join(", "))
            });
            next.push(format!("  \\/ {}{}", ranges.collect::<String>(), apply(operator, &params)));
        }
        let ends = if model.done.is_some() { "Broken \\/ Done" } else { "Broken" };
        code.push(format!("\\* The search ends here, and that is no deadlock.\nRest == IF {ends} THEN UNCHANGED vars ELSE FALSE"));
        next.push("  \\/ Rest".into());

        let mut start: Vec<String> = variables.iter().zip(&model.state).map(|(name, v)| format!("{name} = {}", to_tla(program, &v.start, v.ty))).collect();
        start.extend(panic.iter().map(|name| format!("{name} = 0")));
        // Register 1 counts the states, for the limit.
        start.push("TLCSet(1, 0)".into());
        code.push(format!("Init == {}", start.join(" /\\ ")));
        code.push(format!("Next ==\n{}", next.join("\n")));
        code.push(format!("\\* TLC gives up after this many states. Register 1 counts them.\n{LIMIT} == TLCSet(1, TLCGet(1) + 1) /\\ TLCGet(1) <= {limit}"));

        let mut head = format!("---- MODULE {MODULE} ----\n\\* Made by `amy tla` from {path}. TLC {VERSION} checks it with\n\\*   java -cp tla2tools.jar tlc2.TLC -config {MODULE}.cfg {MODULE}\n");
        for (i, site) in t.sites.iter().enumerate() {
            head += &format!("\\* Panic {}: {}, {}\n", i + 1, sources.position(site.span), site.what.replace(['\n', '\r'], " "));
        }
        head += "EXTENDS Integers, Sequences, TLC\n";
        let body = [t.preamble(), t.definitions, rules].concat().join("\n\n");
        let code = code.join("\n\n");
        let has_null = body.contains(NULL) || code.contains(NULL);
        if has_null {
            head += &format!("CONSTANT {NULL}\n");
        }
        let all: Vec<&str> = variables.iter().chain(&panic).map(String::as_str).collect();
        head += &format!("VARIABLES {}\nvars == <<{}>>\n\n{body}\n", all.join(", "), all.join(", "));
        Ok(Spec { parts: [head, code], has_null, properties, actions, variables, panic, sites: t.sites })
    }

    /// The specification. Nothing is searched behind a state in which one of `failed` does not hold.
    pub fn module(&self, failed: &[Failure]) -> String {
        let mut broken = Vec::new();
        let mut before = self.parts[0].clone();
        if let Some(panic) = &self.panic {
            let known = failed.iter().filter_map(|failure| if let Failure::Panic(site) = failure { Some(format!(", {site}")) } else { None });
            before += &format!("\n{} == {panic} \\in {{0{}}}\n", self.operator(Property::NoPanic), known.collect::<String>());
            broken.push(format!("{panic} # 0"));
        }
        broken.extend(failed.iter().filter(|failure| failure.hides()).map(|failure| {
            let Failure::Of(property) = failure else { unreachable!("nothing comes after a panic") };
            format!("~{}", self.operator(*property))
        }));
        let broken = if broken.is_empty() { "FALSE".into() } else { broken.join(" \\/ ") };
        let after = &self.parts[1];
        format!("{before}\n\\* Nothing happens after this.\nBroken == {broken}\n\n{after}\n====\n")
    }

    fn operator(&self, property: Property) -> &str {
        self.properties.iter().find(|(other, _)| *other == property).map_or("", |(_, name)| name)
    }

    /// The configuration that checks `open`.
    pub fn config(&self, open: &[Property]) -> String {
        let mut config = String::new();
        if self.has_null {
            config += &format!("CONSTANT {NULL} = {NULL}\n");
        }
        config += &format!("INIT Init\nNEXT Next\nCHECK_DEADLOCK {}\n", if open.contains(&Property::NoDeadlock) { "TRUE" } else { "FALSE" });
        for (property, name) in &self.properties {
            if open.contains(property) && !name.is_empty() {
                config += &format!("INVARIANT {name}\n");
            }
        }
        config + &format!("INVARIANT {LIMIT}\n")
    }
}
