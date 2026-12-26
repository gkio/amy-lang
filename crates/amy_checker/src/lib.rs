//! Name resolution, type inference and lowering of the syntax tree to typed IR.
//!
//! Generic code is checked once per set of type arguments, with those types known. That keeps
//! one pass for generic and plain code, and every type in the output is concrete.
pub mod again;
pub mod end;
mod ask;
mod body;
mod call;
mod change;
mod closure;
mod constant;
mod evaluate;
mod facts;
mod fail;
mod follow;
mod foreign;
mod group;
mod inspect;
mod join;
mod keep;
mod own;
mod pattern;
mod part;
pub mod reach;
mod rows;
mod send;
pub mod stack;
mod iterate;
pub mod layout;
mod lend;
mod limit;
mod update;
mod whole;

use amy_ast::*;
use amy_hir::{Binding, Callee, Function, Local, Pending, E, K, L, SPECIAL_NAMES};
use amy_ast::intern::{Map, Name, Set};
use amy_common::pool::{Id, List};
use amy_common::phases::{recording, timed};
use amy_common::source::{err, Diag, Res, Source, Sources, Span};
use amy_common::target::Target;
use body::add_statement;
use amy_hir::types::{Ty, Types, ARRAY, I64, MAP, NEVER, NULL, STR, STRING, T, TUPLE, U8, VOID};
pub use ask::{meanings, offers, Kind, Meaning, Offer};
pub use keep::Kept;
use ask::Question;
use closure::{Closure, FnType, Outer, Use};
use change::Spared;
use lend::{Lenders, Of};
use own::Used;
use fail::CANNOT_FAIL;
use whole::Need;
use group::Work;
use join::Maker;
use std::collections::hash_map;
use std::ops::Range;
use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::Arc;

/// Stops generic code that instantiates itself with ever larger types. Hand-written types nest
/// a few levels deep.
const MAX_TYPE_DEPTH: u32 = 32;
/// How many bytes an array of a fixed length can take, and so how many items it can have.
const MAX_FIXED: u64 = 65536;
/// The fields of a tuple, named as in JavaScript.
const PARTS: [&str; 16] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"];

/// Depth alone does not stop code that branches into two larger types at every level.
const MAX_INSTANCES: usize = 1 << 16;

/// Such code shows much earlier: a function asks for itself with a larger type, that one with an even larger one, and so
/// on. That many times in a row is no coincidence, once there are more functions than anybody follows by hand.
const MAX_GROWTH: u32 = 8;
const MANY_INSTANCES: usize = 1 << 11;

/// How many types are looked at to find what a union can be. Only one that contains itself has more, which is refused.
const MAX_LEAVES: usize = 1 << 12;

/// The modules that every program can use without importing them. They are loaded first, in this order.
pub const EVERYWHERE: [&str; 2] = ["core", "json"];

/// The module that shows a value without a `format`. Only a program that prints one needs it, and an editor.
pub const INSPECTOR: &str = "log";

/// The functions of `std/core/memory.web.amy`, which only programs for the web have, and what they stand for: functions of C, and a table.
const INSTEAD_OF_C: [(&str, &str); 10] = [
    ("malloc", "takeBlock"), ("realloc", "resizeBlock"), ("calloc", "takeEmpty"), ("free", "freeBlock"), ("aligned_alloc", "takeAligned"),
    ("amy.copyBlock", "copyBlock"), ("memcmp", "compareBlocks"), ("memchr", "findByte"), ("strlen", "lengthOfText"),
    ("amy_powersOfTen", "powersOfTen"),
];

/// Where `std/test.amy` calls this, the program calls `spend` before each allocation and copy.
const COUNTS: &str = "amy_counts";

/// The name of the type parameter that stands for a function passed to a parameter. No program can use it.
const FUNCTION: &str = "(function)";

pub type Fields = Arc<[(Name, Ty)]>;

#[derive(Clone)]
pub struct Loaded {
    pub module: Arc<Module>,
    /// For each import, the index of the module it names. After those, modules it needs without naming them.
    pub imports: Vec<usize>,
    pub source: Source,
    /// Whether it belongs to the standard library.
    pub standard: bool,
}

pub struct Program {
    pub types: Types,
    pub functions: Vec<Function>,
    /// The arrays and structs that exist once and never change, worked out.
    pub tables: Vec<E>,
    /// The name of each function, as in `f` and `Point.f`.
    pub names: Vec<String>,
    /// The names of struct types, unions and enums, by their numbers.
    pub structs: Vec<Name>,
    pub unions: Vec<Name>,
    pub enums: Vec<Name>,
    pub externs: Vec<Extern>,
    /// For each file, the libraries that its `extern` functions are in. A file comes after those it imports.
    pub libraries: Vec<Vec<Library>>,
    /// What has to run before `main`, if C can call functions of the program: that may happen on any thread.
    pub prepare: Option<usize>,
    /// The functions that C can call by these names.
    pub for_c: Vec<(Name, usize)>,
    /// What has to run before each allocation and copy, if a test has a budget for them.
    pub spend: Option<usize>,
    pub shapes: Shapes,
    /// What each file does by itself that runs.
    pub mains: Vec<Function>,
    /// The function that prints an error nothing handled.
    pub report: usize,
    /// Writes what was printed, and the same for the end of the program.
    pub flush: usize,
    pub finish: usize,
    /// Finds memory for a box of a given size, and takes it back.
    pub take_box: usize,
    pub free_box: usize,
    /// The functions that end the program with a message, the second one if an index is wrong.
    pub panic: usize,
    pub outside: usize,
    /// What has to run first for the program to say that its stack is full.
    pub watch: usize,
    /// On the web, the functions that are called in place of those of C.
    pub instead: Vec<(&'static str, usize)>,
    /// Why the compiler copies the texts at these places.
    pub copied: Vec<(Span, Why)>,
    /// The calls that go through an array which another call just made, and why that array is still made, if it is.
    pub joined: Vec<(Span, Option<String>)>,
    /// Whether the program can have more than one thread: anything takes the address of a function for another thread,
    /// which is how the standard library starts them, or C can call its functions.
    pub starts_threads: bool,
    /// The functions with a call of themselves.
    pub recursive: Vec<usize>,
    /// Only the library and the code that is generated differ, so whoever loads the files says it.
    pub target: Target,
}

/// What the types in use are made of.
#[derive(Clone, Default)]
pub struct Shapes {
    /// The fields of structs, and the members of choices.
    pub fields: Map<Ty, Fields>,
    /// Structs that contain themselves by way of a choice. In every choice, these are stored in a box: memory of their
    /// own, of which the choice only holds the address.
    pub recursive: Set<Ty>,
    /// Structs that contain themselves without that, which is a mistake. Nothing may ask how large they are.
    endless: Vec<Ty>,
    /// Structs whose fields stay in the order in which they are written, as in C.
    pub for_c: Set<Ty>,
    /// Enums with so many members that their byte has no values to spare.
    crowded: Set<usize>,
    /// For types with a `drop` method, the function it became.
    pub drops: Map<Ty, usize>,
    /// Whether each of these types needs dropping. Remembered, since a small type can contain the
    /// same type a great many times over.
    needs_drop: Vec<Option<bool>>,
}

impl Shapes {
    /// Whether the member `i` of a choice is stored in a box.
    pub fn is_boxed(&self, choice: Ty, i: usize) -> bool {
        self.recursive.contains(&self.fields[&choice][i].1)
    }

    /// Whether something must happen when a value of type `t` goes away. Such values have one
    /// owner and are moved; all others are copied.
    pub fn needs_drop(&self, t: Ty) -> bool {
        self.needs_drop.get(t.index()) == Some(&Some(true))
    }

    /// Works out `needs_drop` for a type whose fields are recorded.
    fn settle(&mut self, t: Ty, types: &Types) -> bool {
        if let Some(Some(known)) = self.needs_drop.get(t.index()) {
            return *known;
        }
        // Nobody knows what a kept function took with it, so all of them are asked to drop that.
        let kept = matches!(types.kind(t), T::Function(..));
        let Some(fields) = self.fields.get(&t).cloned().or(kept.then(|| Arc::new([]) as Fields)) else { return false };
        // A box has to be freed. This also ends the recursion for a type that contains itself.
        let boxed = types.is_choice(t) && (0..fields.len()).any(|i| self.is_boxed(t, i));
        let needs_drop = kept || boxed || self.drops.contains_key(&t) || fields.iter().any(|(_, f)| self.settle(*f, types));
        if self.needs_drop.len() <= t.index() {
            self.needs_drop.resize(t.index() + 1, None);
        }
        self.needs_drop[t.index()] = Some(needs_drop);
        needs_drop
    }
}

/// The functions of C that work on memory and do nothing that anybody else could notice.
const MEMORY: [&str; 10] = ["calloc", "free", "malloc", "memchr", "memcmp", "memcpy", "memmove", "memset", "realloc", "strlen"];

/// More functions of the C library, in front of which nothing has to be written: they do not print, wait, end the program or
/// call a function that they were given, and nothing they return depends on what was printed. They are known by their names,
/// which C and POSIX keep for them. One that is missing only costs time, so in doubt it is missing: everything about files,
/// what can wait for another computer, and what programs only call once.
const QUIET: &[&[&str]] = &[
    // Memory.
    &[
        "aligned_alloc", "bcmp", "bcopy", "bzero", "explicit_bzero", "memccpy", "memmem", "mempcpy", "memrchr", "posix_memalign", "reallocarray",
        "reallocf", "strdup", "strndup",
    ],
    // Texts in memory.
    &[
        "stpcpy", "stpncpy", "strcasecmp", "strcasestr", "strcat", "strchr", "strchrnul", "strcmp", "strcoll", "strcpy", "strcspn", "strlcat",
        "strlcpy", "strncasecmp", "strncat", "strncmp", "strncpy", "strnlen", "strnstr", "strpbrk", "strrchr", "strsep", "strspn", "strstr",
        "strtok", "strtok_r", "strxfrm",
    ],
    // Patterns, which are for texts in memory as well.
    &["fnmatch", "regcomp", "regerror", "regexec", "regfree"],
    // Single characters, and texts of wide ones.
    &[
        "isalnum", "isalpha", "isascii", "isblank", "iscntrl", "isdigit", "isgraph", "islower", "isprint", "ispunct", "isspace", "isupper",
        "iswalnum", "iswalpha", "iswdigit", "iswlower", "iswprint", "iswpunct", "iswspace", "iswupper", "isxdigit", "mblen", "mbrlen", "mbrtowc",
        "mbstowcs", "mbtowc", "tolower", "toupper", "towlower", "towupper", "wcrtomb", "wcslen", "wcstombs", "wcswidth", "wctomb", "wcwidth",
    ],
    // Numbers, also from and to texts in memory. What only takes and returns fractions needs no list.
    &[
        "abs", "asprintf", "atof", "atoi", "atol", "atoll", "div", "ffs", "ffsl", "ffsll", "frexp", "frexpf", "ilogb", "ilogbf", "imaxabs", "imaxdiv",
        "jn", "labs", "ldexp", "ldexpf", "ldiv", "lgamma_r", "llabs", "lldiv", "llrint", "llrintf", "llround", "llroundf", "lrint", "lrintf",
        "lround", "lroundf", "modf", "modff", "nan", "nanf", "remquo", "remquof", "scalbln", "scalblnf", "scalbn", "scalbnf", "sincos", "sincosf",
        "snprintf", "sprintf", "sscanf", "strtod", "strtof", "strtoimax", "strtol", "strtoll", "strtoul", "strtoull", "strtoumax", "yn",
    ],
    // Clocks and dates, but not what waits for a time.
    &[
        "asctime", "asctime_r", "clock", "clock_getres", "clock_gettime", "clock_gettime_nsec_np", "ctime", "ctime_r", "difftime", "gettimeofday",
        "gmtime", "gmtime_r", "localtime", "localtime_r", "mach_absolute_time", "mktime", "strftime", "strptime", "time", "timegm",
    ],
    // Random numbers. `getentropy` and `getrandom` are not here: right after the computer has started, they can wait.
    &[
        "arc4random", "arc4random_buf", "arc4random_uniform", "erand48", "jrand48", "lrand48", "mrand48", "nrand48", "rand", "rand_r", "random",
        "seed48", "srand", "srand48", "srandom",
    ],
    // What the system says about the program: its environment, its numbers and its limits.
    &[
        "getegid", "getenv", "geteuid", "getgid", "getpagesize", "getpid", "getppid", "getrlimit", "getrusage", "gettid", "getuid", "pthread_equal",
        "pthread_self", "putenv", "sched_getcpu", "secure_getenv", "setenv", "sysconf", "times", "unsetenv",
    ],
    // The last error. Writing something before asking for it could even change it.
    &["__errno_location", "__error", "strerror", "strerror_r"],
];

pub struct Extern {
    pub name: Name,
    pub params: Vec<Ty>,
    pub ret: Ty,
    pub variadic: bool,
    /// Whether it could wait or print. What the program printed has to be written before that.
    pub noticeable: bool,
    /// Whether it belongs to the mathematics of the standard library: the result depends on the arguments and nothing else.
    pub pure: bool,
    /// Whether nobody outside of the program notices what it does, see `reach.rs`.
    pub inward: bool,
    /// The file that declares it.
    pub module: usize,
}

/// A file to run, or a part of it: the statements at its top level that start in this part of its text. The parts one after
/// another do what the file does.
#[derive(Clone, Debug)]
pub struct Entry {
    pub file: usize,
    pub from: usize,
    pub to: usize,
    pub of: usize,
}

impl Entry {
    pub fn whole(file: usize) -> Entry {
        Entry { file, from: 0, to: 1, of: 1 }
    }

    pub fn is_whole(&self) -> bool {
        self.to - self.from == self.of
    }

    /// Where its statements start, in a text of this size.
    pub fn starts(&self, size: usize) -> Range<usize> {
        size * self.from / self.of..size * self.to / self.of
    }
}

/// Checks a program whose first modules are those in `EVERYWHERE`, and that runs `entries`. `tests` is the module that has to
/// hear when a file got to its end, if there is one. `inspector` reads the module `INSPECTOR`, if it turns out to be missing.
///
/// What it leaves unsaid only shows on the way: that a function changes a parameter, or that a text needs a
/// copy. By then, code that depends on it may be done. So everything is checked again, until nothing new shows. The functions of
/// the program come first each time, since it shows in them: `own_first` ends as soon as they are done if there is something new.
pub fn check(modules: &[Loaded], sources: &Sources, entries: &[Entry], tests: Option<usize>, inspector: impl Fn() -> Loaded) -> Result<Program, Vec<Diag>> {
    let late = OnceCell::new();
    let all = || modules.iter().chain(late.get());
    let mut implied = Set::default();
    let (mut copied, mut spared) = (Map::default(), Map::default());
    let (mut c, [report, flush, finish, take_box, free_box, panic, outside, watch], mains) = loop {
        let round = |_: &_| format!("with {} things implied", implied.len());
        let (mut c, needed, mut mains) = timed("round of checking*", round, || {
            let mut c = Checker::new(all().collect(), sources, implied.clone());
            let (needed, mains) = c.run(entries, tests);
            (c, needed, mains)
        });
        if c.needs_inspector && late.get().is_none() {
            late.get_or_init(&inspector);
            continue;
        }
        let outcome = c.outcome(&mut spared);
        copied.extend(std::mem::take(&mut c.copied));
        match outcome {
            Ok(errors) if errors.is_empty() => {
                timed("lend texts", |_| String::new(), || c.lend_texts(&mut mains));
                break (c, needed, mains);
            }
            Ok(errors) => return Err(errors),
            Err(found) => implied.extend(found),
        }
    };
    // The standard library starts threads only with functions that it passes on, and `starts_threads` knows about those.
    let own = |e: &Extern| !c.modules[e.module].standard && e.name.text() == "pthread_create";
    let starts_threads = c.starts_threads || c.externs.iter().any(own);
    let libraries = all().map(|m| m.module.libraries.clone()).collect();
    let structs = c.structs.iter().map(|s| s.decl.name).collect();
    let (unions, enums) = (c.unions.iter().map(|(u, _)| u.name).collect(), c.enums.iter().map(|e| e.name).collect());
    let instead = std::mem::take(&mut c.instead);
    let makers = c.makers();
    let (names, functions) = c.instances.into_iter().map(|i| match i.state {
        State::Done(function) => (i.name, *function),
        _ => unreachable!("unchecked function without an error"),
    }).unzip();
    let mut program = Program { functions, tables: c.tables, types: c.types, names, structs, unions, enums, externs: c.externs, libraries, prepare: c.prepare, for_c: c.for_c, spend: c.spend, shapes: c.shapes, mains, report, flush, finish, take_box, free_box, panic, outside, watch, instead, copied: copied.into_iter().collect(), joined: Vec::new(), starts_threads, recursive: c.recursive.into_iter().collect(), target: Target::HERE };
    program.joined = timed("join", |joined: &Vec<_>| format!("{} calls", joined.len()), || join::join(&mut program, sources, makers));
    Ok(program)
}

struct Checker<'a> {
    modules: Vec<&'a Loaded>,
    sources: &'a Sources,
    /// The module whose names are in scope, and the type arguments in effect.
    module: usize,
    targs: Vec<(Name, Ty)>,
    types: Types,
    /// The types that every program has.
    named: Map<Name, Ty>,
    scopes: Vec<Map<Name, Named>>,
    decls: Vec<Decl<'a>>,
    /// For functions whose result is changed somewhere, the version for that. Both are in `decls`.
    lending: Map<usize, usize>,
    structs: Vec<Group<&'a Struct>>,
    enums: Vec<&'a Enum>,
    /// With the module that declares each.
    unions: Vec<(&'a Union, usize)>,
    /// Of functions without type parameters.
    signatures: Map<usize, Rc<Parameters>>,
    constants: Vec<Constant>,
    /// What stands for a constant in the value of another one, and its type unless that depends on the use.
    uses: Map<usize, (K, Option<Ty>)>,
    /// The values of constants that are made of others, for each type that they are used as.
    values: Map<(usize, Ty), K>,
    /// Those being worked out by running functions, innermost last.
    making: Vec<usize>,
    /// How deep the code is that does that.
    depth: usize,
    tables: Vec<E>,
    /// Where the defaults are written that are being filled in, to notice one that needs itself.
    filling: Vec<Span>,
    /// The other names for types that are being looked up, to notice one that needs itself.
    naming: Vec<usize>,
    instead: Vec<(&'static str, usize)>,
    prepare: Option<usize>,
    for_c: Vec<(Name, usize)>,
    spend: Option<usize>,
    extends: Vec<Group<&'a Extend>>,
    /// The names of all methods that are generators.
    generators: Set<Name>,
    /// Whether a value without a `format` is printed, and `INSPECTOR` is not there.
    needs_inspector: bool,
    /// How the body of the last loop over a generator can be left.
    jumped: Option<iterate::Jump>,
    shapes: Shapes,
    externs: Vec<Extern>,
    extern_ids: Map<usize, usize>,
    instances: Vec<Instance>,
    instance_ids: Map<(usize, Vec<Ty>), usize>,
    closures: Vec<Closure>,
    /// What the function whose ownership was checked last uses of the variables around it.
    used: Used,
    /// The instances that start or end tasks.
    works: Map<usize, Work>,
    /// Those with a call of themselves.
    recursive: Set<usize>,
    lenders: Lenders,
    /// Whether nobody asks for a program, only for what is wrong with it.
    only_mistakes: bool,
    f: Frame,
    /// The `user` of the function being checked, and its instance.
    user: Span,
    checking: Option<usize>,
    errors: Vec<Diag>,
    /// Set when generic code creates types without end, to the number of errors before that one. Checking
    /// more would never finish, and what else is found on the way out only follows from it.
    endless: Option<usize>,
    implied: Set<Implied>,
    /// What this attempt adds to that.
    found: Set<Implied>,
    copied: Map<Span, Why>,
    /// Where `text.split(separator)[i]` is, which borrows that part of the text.
    parts: Vec<Span>,
    /// Whether the last attempt ended before everything was checked.
    ended_early: bool,
    /// The texts that are not copied because a function should leave them alone.
    spared: Vec<Spared>,
    /// Types that `complete` is done with.
    completed: Vec<bool>,
    starts_threads: bool,
    /// Where something is changed through the first, it is also changed through the second.
    links: Vec<(Span, Span)>,
    /// The fields that something was known about: the one each is in, and its name. The first stands for a variable itself.
    paths: Vec<(usize, Name)>,
    /// The functions `test` and `run` of the standard module for tests.
    test: Option<(usize, usize)>,
    /// What an editor asks. Then mistakes do not stop the check.
    question: Option<Question<'a>>,
}

/// Something that the program leaves unsaid.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Implied {
    /// Something in the value of the parameter or variable declared here is changed through it.
    Changed(Span),
    /// The same, but only in the version of the function that lends its result for changing.
    Lent(Span),
    /// The text used here, or held by the variable declared here, has to be a copy.
    Copied(Span),
    /// The function that is kept and uses this text takes a copy of it.
    Taken(Span),
    /// A task of the group made here can fail.
    Fails(Span),
    /// A function uses the array or struct declared here, so it is a table.
    Table(Span),
    /// The field used first was checked, but what is second may have changed it since, if anything did. So it counts as not checked.
    Unsure(Span, Span),
}

/// Why the compiler copies a text that the program only names.
#[derive(Clone, Copy)]
pub struct Why {
    pub reason: &'static str,
    /// The other place that is to blame, if one is.
    pub other: Option<Span>,
    /// Whether whoever gets the copy could borrow the text instead, without a change of what the program does.
    pub can_borrow: bool,
}

/// `const limit = 100` outside of functions.
#[derive(Clone, Copy)]
struct Constant {
    module: usize,
    /// The whole statement.
    span: Span,
    name: Name,
    /// Where the name is.
    at: Span,
    ty: Option<Id<TyExpr>>,
    value: Id<Expr>,
    kind: constant::Kind,
    /// Whether functions have to run to make it.
    runs: bool,
    /// Its type and its index into `tables`, if it has a place there.
    table: Option<(Ty, usize)>,
}

struct Named {
    item: Item,
    exported: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Item {
    /// Index into `decls`.
    Func(usize),
    Struct(usize),
    Enum(usize),
    Union(usize),
    /// Index into `constants`.
    Const(usize),
}

/// A function or method as written.
#[derive(Clone, Copy)]
struct Decl<'a> {
    func: &'a Func,
    module: usize,
    owner: Owner<'a>,
    /// Whether this is the version of a function for callers that change what it returns a borrow of. See `lending`.
    lends: bool,
}

#[derive(Clone, Copy)]
enum Owner<'a> {
    None,
    Struct(usize),
    Extend(&'a Extend),
}

/// A struct or `extend` block, with the ids of its methods.
struct Group<D> {
    decl: D,
    module: usize,
    methods: Range<usize>,
}

/// A function with its type arguments filled in, or an arrow function.
struct Instance {
    name: String,
    /// The call that asked for it first. If that is in the standard library, the call which led there.
    user: Span,
    state: State,
    /// The declaration, unless this is an arrow function, and how deep its type arguments are.
    decl: Option<usize>,
    depth: u32,
    /// The instance whose code asked for it first.
    by: Option<usize>,
}

enum State {
    /// The declaration and the type arguments.
    Unchecked(usize, Vec<Ty>),
    InProgress,
    Failed,
    Done(Box<Function>),
}

/// Parameter types as declared, before the passing mode applies.
struct Parameters {
    /// For one that is a function, the type of what is passed.
    types: Vec<Ty>,
    /// The declared types of those that are functions.
    functions: Vec<FnType>,
    /// `None` when only the body can tell.
    ret: Option<Ty>,
}

/// How many letters have to change, go or come to make one name of the other. Two that swapped places count once.
fn distance(a: &str, b: &str) -> usize {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut rows = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            rows[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let changed = rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]);
                let swapped = i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1];
                let least = changed.min(rows[i - 1][j] + 1).min(rows[i][j - 1] + 1);
                if swapped { least.min(rows[i - 2][j - 2] + 1) } else { least }
            };
        }
    }
    rows[a.len()][b.len()]
}

/// What to add to "there is no `name`": the one of `names` that was probably meant, or else all of them if they are
/// few. One letter may be wrong, missing, too many or swapped with the next, and two in a long name: more finds
/// `reserve` for `reverse`, which nobody mistyped.
fn did_you_mean(name: &str, mut names: Vec<String>) -> String {
    names.sort();
    names.dedup();
    let near = |other: &&String| (distance(&name.to_lowercase(), &other.to_lowercase()), other.len());
    match names.iter().min_by_key(near) {
        Some(best) if near(&best).0 <= if name.len() < 8 { 1 } else { 2 } => format!("; did you mean `{best}`?"),
        Some(_) if (2..=11).contains(&names.len()) => format!("; it has {}", names.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")),
        _ => String::new(),
    }
}

/// The module of the library that exports `name`, to say which import is missing.
fn library_module(name: &str) -> Option<&'static str> {
    let exports = |text: &str| {
        text.lines().filter_map(|line| line.strip_prefix("export ")).any(|declared| {
            let mut words = declared.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|word| !word.is_empty());
            words.find(|word| !["function", "struct", "ref", "const", "enum", "type", "interface", "extern"].contains(word)) == Some(name)
        })
    };
    amy_std::MODULES.iter().find(|(module, text)| *module != "core" && !module.contains('/') && exports(text)).map(|(module, _)| *module)
}

/// How many were wanted and how many came: "takes 1 argument, but 2 were given".
fn takes(wanted: impl std::fmt::Display, what: &str, given: usize) -> String {
    let wanted = wanted.to_string();
    let (more, were) = (if wanted == "1" { "" } else { "s" }, if given == 1 { "was" } else { "were" });
    format!("takes {wanted} {what}{more}, but {given} {were} given")
}

/// Whether a type as it is written names `name`.
fn names(ast: &Ast, t: TyExpr, name: Name) -> bool {
    let any = |types: List<TyExpr>| ast.types[types].iter().any(|t| names(ast, *t, name));
    match t.kind {
        TyKind::Name(this, args) => this == name || any(args),
        TyKind::Tuple(parts) => any(parts),
        TyKind::Array(inner) | TyKind::Fixed(inner, _) | TyKind::Null(inner) | TyKind::Ref(inner) | TyKind::Own(inner) | TyKind::Mut(inner) => {
            names(ast, ast.types[inner], name)
        }
        TyKind::Fn(id) | TyKind::ForC(id, _) => any(ast.signatures[id].params) || names(ast, ast.types[ast.signatures[id].ret], name),
    }
}

/// The function being checked.
struct Frame {
    ret: Ty,
    locals: Vec<Local>,
    /// Visible locals, innermost last; blocks truncate it on exit.
    visible: Vec<L>,
    /// For each enclosing loop, whether a `break` leaves it. Nothing for a `for...in`, of which no loop is left.
    loops: Vec<Option<bool>>,
    in_unsafe: bool,
    /// If the caller changes what this function returns a borrow of: how many parameters it has.
    lends: Option<usize>,
    known: Known,
    /// Where the program relies on what is known of a field, also in the arrow functions in this function.
    followed: Set<Span>,
    /// What was known of fields, and where that ended.
    forgotten: Vec<(follow::Spot, Span)>,
    /// The variables that hold what a field was known to be, and where that is used.
    claimed: Vec<(L, Span)>,
    /// Variables of a `for...in`, with the field that each is the name of.
    keys: Vec<(L, Name)>,
    /// Whether a `try` around this point allows calls that can fail, and how many of those around it handle errors.
    marked: bool,
    catches: usize,
    /// The groups of tasks whose blocks are not over yet, innermost last.
    groups: Vec<group::Group>,
    /// Whether an error may leave the function, and whether one does.
    fails: bool,
    failed: bool,
    /// The local that receives errors, once there is one, and how many places so far an error can come from.
    error: Option<L>,
    failing: usize,
    /// Whether this is not a function but the value of a table.
    constant: bool,
    /// Whether this is the value of a constant, in which those it is made of are only named: see `K::Constant`.
    named: bool,
    /// Only in an arrow function.
    outer: Option<Box<Outer>>,
    /// Only in the body of a loop over a generator, which is a function as well.
    jump: Option<iterate::Jump>,
    /// Outer variables whose address `unsafe` code takes. A copy would have another one.
    addressed: Vec<L>,
    /// While a question is answered, the expressions the check got to.
    seen: Set<Span>,
    /// And the members that it looked up for the answer.
    looked: Set<Span>,
}

/// What places are known not to be at some point: null if the number is 0, or else that member of a choice or an enum,
/// counting from 1.
type Known = Vec<(follow::Spot, usize)>;

impl Frame {
    fn new(ret: Ty) -> Self {
        Frame { ret, locals: Vec::new(), visible: Vec::new(), loops: Vec::new(), in_unsafe: false, lends: None, known: Vec::new(), followed: Set::default(), forgotten: Vec::new(), claimed: Vec::new(), keys: Vec::new(), marked: false, catches: 0, groups: Vec::new(), fails: true, failed: false, error: None, failing: 0, constant: false, named: false, outer: None, jump: None, addressed: Vec::new(), seen: Set::default(), looked: Set::default() }
    }
}

fn node(k: K, ty: Ty, span: Span) -> E {
    E { k, ty, span }
}

/// If a part of `e` never finishes, the parts after it never run, and `e` never has a value. Then only the
/// parts up to that one are left, so that nothing asks for a value that does not exist.
fn stop_early(e: &mut E) {
    // How many parts run in any case.
    let certain = match e.k {
        // What handles an error runs even if the rest never finishes.
        K::Block(_) | K::Catch(..) => return,
        K::If(..) | K::Loop { .. } | K::Check(..) => 1,
        _ => usize::MAX,
    };
    let (mut count, mut last) = (0, None);
    e.each(&mut |part| {
        if part.ty == NEVER && count < certain && last.is_none() {
            last = Some(count);
        }
        count += 1;
    });
    let Some(last) = last else { return };
    let mut parts = Vec::new();
    e.each_mut(&mut |part| {
        if parts.len() <= last {
            let span = part.span;
            parts.push(std::mem::replace(part, node(K::Void, VOID, span)));
        }
    });
    (e.k, e.ty) = (K::Block(parts), NEVER);
}

impl<'a> Checker<'a> {
    fn new(modules: Vec<&'a Loaded>, sources: &'a Sources, implied: Set<Implied>) -> Self {
        Checker {
            modules,
            sources,
            module: 0,
            targs: Vec::new(),
            types: Types::new(),
            named: Types::named().collect(),
            scopes: Vec::new(),
            decls: Vec::new(),
            lending: Map::default(),
            structs: Vec::new(),
            enums: Vec::new(),
            unions: Vec::new(),
            signatures: Map::default(),
            constants: Vec::new(),
            uses: Map::default(),
            values: Map::default(),
            making: Vec::new(),
            depth: 0,
            tables: Vec::new(),
            filling: Vec::new(),
            naming: Vec::new(),
            prepare: None,
            instead: Vec::new(),
            for_c: Vec::new(),
            spend: None,
            extends: Vec::new(),
            generators: Set::default(),
            needs_inspector: false,
            jumped: None,
            shapes: Shapes::default(),
            externs: Vec::new(),
            extern_ids: Map::default(),
            instances: Vec::new(),
            instance_ids: Map::default(),
            closures: Vec::new(),
            used: Used::default(),
            works: Map::default(),
            recursive: Set::default(),
            lenders: Lenders::default(),
            only_mistakes: false,
            f: Frame::new(VOID),
            user: Span::default(),
            checking: None,
            errors: Vec::new(),
            endless: None,
            implied,
            found: Set::default(),
            copied: Map::default(),
            parts: Vec::new(),
            ended_early: false,
            spared: Vec::new(),
            completed: Vec::new(),
            starts_threads: false,
            links: Vec::new(),
            paths: vec![(0, Name::new(""))],
            test: None,
            question: None,
        }
    }

    /// Checks everything. Returns the functions that every program needs, and those that run.
    fn run(&mut self, entries: &[Entry], tests: Option<usize>) -> ([usize; 8], Vec<Function>) {
        self.declare_items(0, entries);
        let needed = self.needed();
        if self.scopes[0].contains_key(&Name::new(INSTEAD_OF_C[0].1)) {
            self.instead = INSTEAD_OF_C.iter().map(|(c, own)| (*c, self.core(own))).collect();
        }
        self.test = tests.map(|tests| {
            let [test, run] = ["test", "run"].map(|name| self.function_of(tests, name));
            (test, self.instance(run, Vec::new(), Span::default()))
        });
        (needed, self.entries(entries, tests, 0))
    }

    /// The functions that every program needs.
    fn needed(&mut self) -> [usize; 8] {
        ["reportError", "flush", "finish", "takeBox", "freeBox", "panic", "outside", "watchStack"].map(|name| self.core(name))
    }

    /// Checks the statements that run, and then the instances from `next` on.
    fn entries(&mut self, entries: &[Entry], tests: Option<usize>, mut next: usize) -> Vec<Function> {
        self.module = self.modules.len() - 1;
        self.look_at_declarations();
        let mut mains = Vec::new();
        for entry in entries {
            match self.main(entry, tests) {
                Ok(main) => {
                    self.name_written(Of::Main(mains.len()));
                    mains.push(main);
                }
                Err(e) => self.errors.push(e),
            }
        }
        for unused in [false, true] {
            if unused {
                self.look_at_unused();
            }
            self.ended_early = !self.own_first(&mut next);
            if self.ended_early {
                return mains;
            }
        }
        self.definitions();
        mains
    }

    /// Checks the instances from `next` on, but always the functions of the program before those of the library. What is implied shows
    /// in them, and then all is checked again, so it ends as soon as they are done. Returns whether everything was checked.
    fn own_first(&mut self, next: &mut usize) -> bool {
        let (mut own, mut copied) = (*next, Vec::new());
        loop {
            while own < self.instances.len() && self.endless.is_none() {
                if let State::Unchecked(decl, _) = self.instances[own].state && !self.modules[self.decls[decl].module].standard {
                    self.function(own);
                }
                own += 1;
            }
            // Whoever asks about a file in an editor only asks once.
            if self.question.is_none() && self.endless.is_none() {
                if let Some(first) = self.copy_alone(&mut copied) {
                    own = first;
                    continue;
                }
                self.found.extend(copied.drain(..));
                if !self.found.is_empty() {
                    return false;
                }
            }
            while *next < self.instances.len() && !matches!(self.instances[*next].state, State::Unchecked(..)) {
                *next += 1;
            }
            if *next == self.instances.len() || self.endless.is_some() {
                return true;
            }
            self.function(*next);
        }
    }

    /// If nothing was found but texts that have to be copied, only the functions around them can need more. So these are checked again right
    /// away, before all of them are. Moves what was found to `copied`, and returns the first of those functions, or `None` if there is more to it.
    fn copy_alone(&mut self, copied: &mut Vec<Implied>) -> Option<usize> {
        if self.found.is_empty() {
            return None;
        }
        let mut around = Set::default();
        for implied in &self.found {
            let Implied::Copied(at) = implied else { return None };
            let holds = |decl: &Decl| {
                let module: &Loaded = self.modules[decl.module];
                let body = decl.func.body.map(|body| &module.module.ast.stmts[body]);
                !module.standard && matches!(body, Some([first, .., last] | [first @ last]) if first.span.lo <= at.lo && at.hi <= last.span.hi)
            };
            let before = around.len();
            around.extend(self.decls.iter().enumerate().filter(|(_, decl)| holds(decl)).map(|(id, _)| id));
            // At the top level, or in the default of a parameter.
            if around.len() == before {
                return None;
            }
        }
        let again: Vec<_> = self.instance_ids.iter().filter(|((decl, _), id)| around.contains(decl) && matches!(self.instances[**id].state, State::Done(_) | State::Failed)).map(|((decl, targs), id)| (*id, *decl, targs.clone())).collect();
        let first = again.iter().map(|(id, ..)| *id).min()?;
        for (id, decl, targs) in again {
            self.instances[id].state = State::Unchecked(decl, targs);
        }
        copied.extend(self.found.iter().copied());
        self.implied.extend(self.found.drain());
        Some(first)
    }

    /// What the check came to: all mistakes. Fails with what turned out to be implied and was not known before. `spared` has
    /// the texts that no attempt so far copied, although they are borrowed while what they are in changes.
    fn outcome(&mut self, spared: &mut Map<Span, Why>) -> Result<Vec<Diag>, Set<Implied>> {
        timed("spare texts", |_| String::new(), || self.settle_spared(spared));
        if !self.errors.is_empty() && self.found.is_empty() {
            // Where a copy of one made another one needless, only that helps against a mistake that `own` tried to avoid.
            spared.drain().for_each(|(place, why)| self.copy_text(place, why));
        }
        if !self.found.is_empty() && self.endless.is_none() {
            self.follow_links();
            return Err(std::mem::take(&mut self.found));
        }
        let mut errors = std::mem::take(&mut self.errors);
        errors.truncate(self.endless.map_or(usize::MAX, |before| before + 1));
        // Several callers can run into the same mistake in a callee's declaration.
        errors.sort_by_key(|d| d.span.lo);
        errors.dedup_by_key(|d| d.span);
        Ok(errors)
    }

    /// Checks the instances from `next` on. Checking one can add more; the list doubles as the queue.
    fn functions(&mut self, next: &mut usize) {
        while *next < self.instances.len() && self.endless.is_none() {
            if matches!(self.instances[*next].state, State::Unchecked(..)) {
                self.function(*next);
            }
            *next += 1;
        }
    }

    /// The instances of the methods with which `join.rs` can do without an array.
    fn makers(&self) -> Map<usize, Maker> {
        let maker = |decl: &Decl| match (decl.module, decl.owner, decl.func.name.text()) {
            (0, Owner::Extend(_), "map") => Some(Maker::Map),
            (0, Owner::Extend(_), "filter") => Some(Maker::Filter),
            _ => None,
        };
        self.instances.iter().enumerate().filter_map(|(i, instance)| Some((i, maker(&self.decls[instance.decl?])?))).collect()
    }

    fn ast(&self) -> &'a Ast {
        let module: &'a Loaded = self.modules[self.module];
        &module.module.ast
    }

    /// Notes something implied, so that the next attempt knows. If this one already did, it was no help.
    fn imply(&mut self, implied: Implied) -> bool {
        let new = !self.implied.contains(&implied);
        if new {
            self.found.insert(implied);
        }
        new
    }

    /// The same for a text that has to be a copy.
    fn imply_copy(&mut self, implied: Implied, reason: &'static str, other: Span, can_borrow: bool) -> bool {
        let new = self.imply(implied);
        if new {
            self.copied.entry(implied.span()).or_insert(Why { reason, other: Some(other), can_borrow });
        }
        new
    }

    /// Notes that what `through` stands for is in `place`.
    fn link(&mut self, through: Span, place: &E) {
        let mut root = place;
        while let K::Field(base, _) | K::Index(base, _) | K::Member(base, _) | K::Deref(base) = &root.k {
            root = base;
        }
        if let K::Local(l) = root.k && self.may_change(place.ty) && self.unsaid(l) {
            self.links.push((through, self.f.locals[l].span));
        }
    }

    /// Adds what follows from the links. The next attempts would find it as well, but only one step each, so a
    /// long chain of calls would take as many.
    fn follow_links(&mut self) {
        let mut before = 0;
        while before < self.found.len() {
            before = self.found.len();
            // Callers are usually checked before what they call.
            for (through, place) in self.links.iter().rev() {
                let place = Implied::Changed(*place);
                if self.found.contains(&Implied::Changed(*through)) && !self.implied.contains(&place) {
                    self.found.insert(place);
                }
            }
        }
    }

    /// How a parameter of type `ty` is passed. One that its function changes something in is `mut`, said or not.
    fn mode(&self, p: &Param, ty: Ty) -> Mode {
        let changed = Implied::Changed(p.span);
        let changed = self.implied.contains(&changed) || self.found.contains(&changed);
        // Another instance of a generic function may have a number here.
        if changed && p.mode == Mode::Borrow && self.may_change(ty) { Mode::Mut } else { p.mode }
    }

    /// Whether something in a value of type `t` can change while it stays the same value.
    fn may_change(&self, t: Ty) -> bool {
        let t = self.types.payload(t);
        self.is_object(t) || matches!(self.types.kind(t), T::Closure(..))
    }

    /// Whether `t` is an array, a struct of the program or a union, which can be one: something that two names can stand
    /// for in JavaScript.
    fn is_object(&self, t: Ty) -> bool {
        matches!(self.types.kind(t), T::Struct(id, _) if *id != STRING) || matches!(self.types.kind(t), T::Fixed(..)) || self.types.is_union(t)
    }

    fn in_unsafe(&self) -> bool {
        self.f.in_unsafe
    }

    /// Runs `f` with another module's names and other type arguments in effect.
    fn within<R>(&mut self, module: usize, targs: Vec<(Name, Ty)>, f: impl FnOnce(&mut Self) -> R) -> R {
        let outer = (std::mem::replace(&mut self.module, module), std::mem::replace(&mut self.targs, targs));
        let r = f(self);
        (self.module, self.targs) = outer;
        r
    }

    /// The instance of a function of the core library that is not generic.
    fn core(&mut self, name: &'static str) -> usize {
        self.instance(self.core_function(name), Vec::new(), Span::default())
    }

    /// The declaration of a function of the core library.
    fn core_function(&self, name: &'static str) -> usize {
        self.function_of(0, name)
    }

    /// The declaration of a function of a module that has it.
    fn function_of(&self, module: usize, name: &'static str) -> usize {
        let Item::Func(decl) = self.scopes[module][&Name::new(name)].item else { unreachable!("`{name}` is a function") };
        decl
    }

    // ---- declarations ----

    /// Declares what is in the modules from `first` on. `entries` are those of them that run.
    ///
    /// Registers every name before resolving any, so order in and between files does not matter.
    fn declare_items(&mut self, first: usize, entries: &[Entry]) {
        let run: Set<usize> = entries.iter().map(|entry| entry.file).collect();
        let (structs, unions, constants, decls) = (self.structs.len(), self.unions.len(), self.constants.len(), self.decls.len());
        let extends = self.extends.len();
        for id in first..self.modules.len() {
            let loaded: &'a Loaded = self.modules[id];
            self.module = id;
            self.scopes.push(Map::default());
            let m = &loaded.module;
            for func in &m.funcs {
                self.define(func.name, Item::Func(self.decls.len()), func.exported, func.span);
                self.decls.push(Decl { func, module: id, owner: Owner::None, lends: false });
            }
            for s in &m.structs {
                let index = self.structs.len();
                self.define(s.name, Item::Struct(index), s.exported, s.span);
                let methods = self.declare_methods(&s.methods, Owner::Struct(index));
                if let Some(drop) = s.methods.iter().find(|m| m.name.text() == "drop") {
                    let takes_this = drop.params.first().is_some_and(|p| p.ty.is_none() && p.mode == Mode::Mut);
                    if !takes_this || drop.params.len() > 1 || drop.returns_value || !drop.tparams.is_empty() {
                        let msg = "`drop` must be declared as `mut drop()` and return nothing";
                        self.errors.push(Diag::new(drop.span, msg));
                    }
                }
                if s.borrows {
                    self.types.ref_structs.push(self.structs.len());
                }
                if s.interface {
                    self.types.interfaces.push(self.structs.len());
                }
                self.structs.push(Group { decl: s, module: id, methods });
            }
            for e in &m.extends {
                let methods = self.declare_methods(&e.methods, Owner::Extend(e));
                self.extends.push(Group { decl: e, module: id, methods });
            }
            for e in &m.enums {
                self.define(e.name, Item::Enum(self.enums.len()), e.exported, e.span);
                if e.members.len() > layout::FREE as usize {
                    self.shapes.crowded.insert(self.enums.len());
                }
                self.enums.push(e);
                if e.members.len() > 256 {
                    self.errors.push(Diag::new(e.span, "an enum can have up to 256 members"));
                }
            }
            for u in &m.unions {
                self.define(u.name, Item::Union(self.unions.len()), u.exported, u.span);
                self.unions.push((u, id));
                if u.members.len() > 255 {
                    self.errors.push(Diag::new(u.span, "a `type` can have up to 255 members"));
                }
            }
            // A file comes after those it imports.
            for (import, from) in loaded.module.imports.iter().zip(&loaded.imports) {
                for ((name, span), source) in import.names.iter().zip(&import.sources) {
                    match self.scopes[*from].get(source) {
                        Some(Named { item, exported: true }) => self.define(*name, *item, import.exported, *span),
                        found => {
                            let problem = if found.is_some() { "does not export" } else { "has no" };
                            let msg = format!("\"{}\" {problem} `{source}`", import.path);
                            self.errors.push(Diag::new(*span, msg));
                        }
                    }
                }
            }
            self.declare_constants(run.contains(&id));
        }
        self.check_constants(constants, entries);
        let builtin = |id: usize| self.structs[id].decl.name.text();
        let first = ["Array", "String", "Map", "Tuple"];
        assert_eq!([ARRAY, STRING, MAP, TUPLE].map(builtin), first, "std/core.amy declares these first");
        // Code without type parameters is checked even if nothing uses it.
        for id in structs..self.structs.len() {
            if self.structs[id].decl.tparams.is_empty() {
                let ty = self.types.add(T::Struct(id, Vec::new()));
                let result = self.complete(ty, self.structs[id].decl.span);
                self.errors.extend(result.err());
            } else {
                let result = self.check_defaults(id, &[]);
                self.errors.extend(result.err());
            }
        }
        for id in unions..self.unions.len() {
            let (union, module) = self.unions[id];
            if union.tparams.is_empty() {
                // With one member, it is another name for that type.
                let ty = match union.members[..] {
                    [only] => self.within(module, Vec::new(), |c| c.ty(only)),
                    _ => Ok(self.types.add(T::Union(id, Vec::new()))),
                };
                let result = ty.and_then(|ty| self.complete(ty, union.span));
                self.errors.extend(result.err());
            }
        }
        let result = self.check_hidden(extends);
        self.errors.extend(result.err());
        for id in decls..self.decls.len() {
            self.check_limits(id);
            if self.is_abstract(id) {
                let result = self.abstract_signature(id);
                self.errors.extend(result.err());
            } else if self.decls[id].func.body.is_none() {
                let result = self.within(self.decls[id].module, Vec::new(), |c| c.external(id));
                self.errors.extend(result.err());
            } else if self.decls[id].func.for_c {
                let result = self.within(self.decls[id].module, Vec::new(), |c| c.named_for_c(id));
                self.errors.extend(result.err());
            } else if self.tparams(id).is_empty() {
                self.instance(id, Vec::new(), Span::default());
            }
        }
        // These need all of that.
        for id in constants..self.constants.len() {
            if self.constants[id].runs && self.constants[id].table.is_none() {
                let result = self.table(id);
                self.errors.extend(result.err());
            }
        }
    }

    /// Checks something of another module that does not see the variables around its use.
    fn apart<R>(&mut self, module: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let user = std::mem::replace(&mut self.f, Frame::new(VOID));
        let r = self.within(module, Vec::new(), f);
        self.f = user;
        r
    }

    fn declare_methods(&mut self, methods: &'a [Func], owner: Owner<'a>) -> Range<usize> {
        for func in methods.iter().filter(|m| m.fails && CANNOT_FAIL.contains(&m.name.text())) {
            self.errors.push(Diag::new(func.span, format!("`{}` cannot fail; handle the error in it", func.name)));
        }
        let first = self.decls.len();
        let module = self.module;
        self.generators.extend(methods.iter().filter(|m| m.generator).map(|m| m.name));
        self.decls.extend(methods.iter().map(|func| Decl { func, module, owner, lends: false }));
        first..self.decls.len()
    }

    /// Reports the methods of every `extend` from `first` on that nobody could call, because the type has others with their
    /// names.
    fn check_hidden(&mut self, first: usize) -> Res<()> {
        let own: Vec<usize> = self.extends[first..].iter().filter(|e| !self.modules[e.module].standard).flat_map(|e| e.methods.clone()).collect();
        if own.is_empty() {
            return Ok(());
        }
        let mut count = Map::default();
        for decl in self.decls.iter().filter(|decl| !matches!(decl.owner, Owner::None)) {
            *count.entry(decl.func.name).or_insert(0) += 1;
        }
        for method in own {
            let Decl { func: Func { name, span, .. }, module, owner, .. } = self.decls[method];
            let Owner::Extend(decl) = owner else { unreachable!("these are methods of an `extend`") };
            if count[name] == 1 {
                continue;
            }
            // Types that nothing else fits stand for the type parameters.
            let any = std::iter::successors(Some(VOID), |t| Some(self.types.add(T::Ptr(*t)))).skip(1).take(decl.tparams.len()).collect::<Vec<_>>();
            let env = decl.tparams.iter().map(|p| p.name).zip(any).collect();
            let found = self.within(module, env, |c| {
                let ty = c.ty(decl.target)?;
                c.find(ty, *name, *span)
            })?;
            if let Some((other, _)) = found
                && other != method
            {
                let mut e = Diag::new(*span, format!("this type already has a method `{name}`, which would run instead of this one"));
                if !self.modules[self.decls[other].module].standard {
                    e.note = Some((self.decls[other].func.span, "this is the other one"));
                }
                self.errors.push(e);
            }
        }
        Ok(())
    }

    fn define(&mut self, name: Name, item: Item, exported: bool, span: Span) {
        match self.scopes[self.module].entry(name) {
            hash_map::Entry::Vacant(place) => _ = place.insert(Named { item, exported }),
            hash_map::Entry::Occupied(_) => self.errors.push(Diag::new(span, format!("`{name}` is already defined"))),
        }
    }

    fn lookup(&self, name: Name) -> Option<Item> {
        let everywhere = || self.scopes.iter().take(EVERYWHERE.len()).find_map(|scope| scope.get(&name));
        let shared = || everywhere().filter(|n| n.exported || self.modules[self.module].standard);
        self.scopes[self.module].get(&name).or_else(shared).map(|n| n.item)
    }

    /// Whether code in the current module may use the private parts of `module`. The standard
    /// library counts as one module.
    fn trusted_by(&self, module: usize) -> bool {
        module == self.module || (self.modules[module].standard && self.modules[self.module].standard)
    }

    /// Names that start with `_` are private to the module they are declared in.
    fn require_visible(&self, name: Name, module: usize, span: Span) -> Res<()> {
        if name.text().starts_with('_') && !self.trusted_by(module) {
            return err(span, format!("`{name}` is private to the module that declares it"));
        }
        Ok(())
    }

    /// The module that declares the struct type `t`.
    fn home(&self, t: Ty) -> Option<usize> {
        if let T::Struct(id, _) = self.types.kind(t) { Some(self.structs[*id].module) } else { None }
    }

    /// The type parameters that a function was written with, those of its struct or `extend` block first.
    fn written_tparams(&self, owner: Owner<'a>, func: &'a Func) -> impl Iterator<Item = &'a TypeParam> + use<'a> {
        let outer: &'a [TypeParam] = match owner {
            Owner::None => &[],
            Owner::Struct(id) => &self.structs[id].decl.tparams,
            Owner::Extend(e) => &e.tparams,
        };
        outer.iter().chain(&func.tparams)
    }

    /// Type parameters of a function, those of its struct or `extend` block first. For every parameter that is a
    /// function there is one more at the end, which stands for the closure that is passed.
    fn tparams(&self, decl: usize) -> Vec<Name> {
        let Decl { func, owner, .. } = self.decls[decl];
        let functions = func.params.iter().filter(|p| p.takes_function()).map(|_| Name::new(FUNCTION));
        self.written_tparams(owner, func).map(|p| p.name).chain(functions).collect()
    }

    /// Whether the declared types say that what a function returns is no part of its parameter `i`: the result names
    /// type parameters, and the parameter none of them. In `get(key: K): ref V | null`, a `K` holds no `V`. Where the
    /// function returns, `own` checks that this is so, because `K` and `V` can be the same type.
    fn lends_nothing(&self, decl: usize, i: usize) -> bool {
        let Decl { func, owner, module, .. } = self.decls[decl];
        let (Some(ret), Some(Param { ty: Some(param), .. })) = (func.ret, func.params.get(i)) else { return false };
        let ast = &self.modules[module].module.ast;
        let mut named = self.written_tparams(owner, func).map(|p| p.name).filter(|p| names(ast, ret, *p)).peekable();
        named.peek().is_some() && !named.any(|p| names(ast, *param, p))
    }

    fn name(&self, decl: usize) -> String {
        let Decl { func, owner, .. } = self.decls[decl];
        match owner {
            Owner::Struct(id) => format!("{}.{}", self.structs[id].decl.name, func.name),
            _ => func.name.to_string(),
        }
    }

    // ---- functions ----

    /// Whether a statement at the top level of the current file has nothing to do, as its value is known already.
    fn is_constant(&self, stmt: &Stmt) -> bool {
        let StmtKind::Let { name, .. } = stmt.kind else { return false };
        match self.lookup(self.declared(name).0) {
            Some(Item::Const(id)) if self.constants[id].span == stmt.span => self.constants[id].kind != constant::Kind::Table || self.constants[id].table.is_some(),
            _ => false,
        }
    }

    /// The top level of a file.
    fn main(&mut self, entry: &Entry, tests: Option<usize>) -> Res<Function> {
        self.module = entry.file;
        self.f = Frame::new(VOID);
        let main = &self.modules[self.module].module.main;
        let statements: Vec<&Stmt> = main.iter().filter(|stmt| !self.is_constant(stmt)).collect();
        let mut code = match (entry.is_whole(), tests) {
            (false, Some(tests)) => self.part_of_file(entry, &statements, tests)?,
            _ => {
                let mut code = Vec::new();
                for stmt in statements {
                    let e = self.top_level(stmt)?;
                    add_statement(&mut code, stmt.kind, e);
                }
                code
            }
        };
        let ty = if code.iter().any(|e| e.ty == NEVER) { NEVER } else { VOID };
        if ty != NEVER {
            let ends = self.end_groups(0, 0, Span::default());
            code.extend(self.go_on(ends, Vec::new())?);
        }
        if let (Some(tests), VOID, true) = (tests, ty, entry.to == entry.of) {
            code.push(self.tell(tests, "complete", Vec::new(), Vec::new(), VOID));
        }
        self.finish(None, Vec::new(), node(K::Block(code), ty, Span::default()))
    }

    /// Whether a parameter that was declared there is a variable of the top level, see `share` in the parser.
    fn is_of_top_level(&self, declared: Span) -> bool {
        self.checking.and_then(|id| self.instances[id].decl).is_some_and(|decl| {
            let func = &self.decls[decl].func;
            func.params[..func.shared].iter().any(|p| p.span == declared)
        })
    }

    /// A statement of the current file that is outside of functions.
    fn top_level(&mut self, stmt: &Stmt) -> Res<E> {
        let outer = self.f.visible.len();
        let e = self.statement(stmt.span, |c| c.stmt_node(*stmt))?;
        self.require_new(0, outer)?;
        // Functions see what the file declares wherever that is written, so nothing else can have such a name.
        for i in outer..self.f.visible.len() {
            let Local { name, span, .. } = self.f.locals[self.f.visible[i]];
            let other = self.scopes[self.module].get(&name);
            if other.is_some_and(|other| !matches!(other.item, Item::Const(id) if self.constants[id].span == stmt.span)) {
                self.mistake(span, format!("`{name}` is already defined"))?;
            }
        }
        Ok(e)
    }

    /// A call of a function that the module for tests has for the compiler.
    fn tell(&mut self, tests: usize, function: &'static str, targs: Vec<Ty>, args: Vec<E>, ret: Ty) -> E {
        let decl = self.function_of(tests, function);
        node(K::Call(Callee::Fn(self.instance(decl, targs, Span::default())), args), ret, Span::default())
    }

    fn instance(&mut self, decl: usize, targs: Vec<Ty>, span: Span) -> usize {
        let key = (decl, targs);
        if let Some(id) = self.instance_ids.get(&key) {
            return *id;
        }
        let user = if self.modules[self.module].standard { self.user } else { span };
        let depth = key.1.iter().map(|t| self.types.depth(*t)).max().unwrap_or(0);
        self.instances.push(Instance { name: self.name(decl), user, state: State::Unchecked(decl, key.1.clone()), decl: Some(decl), depth, by: self.checking });
        self.instance_ids.insert(key, self.instances.len() - 1);
        self.instances.len() - 1
    }

    /// Whether this instance is one of ever more of the same function, each for a larger type than the one that asked
    /// for it.
    fn grows(&self, id: usize) -> bool {
        let Instance { decl, mut depth, mut by, .. } = self.instances[id];
        let mut growth = 0;
        // Who asked was there before, so this ends.
        while let Some(id) = by.filter(|_| growth < MAX_GROWTH && depth > 0) {
            let asked = &self.instances[id];
            if asked.decl == decl && asked.depth < depth {
                (growth, depth) = (growth + 1, asked.depth);
            }
            by = asked.by;
        }
        growth == MAX_GROWTH
    }

    fn function(&mut self, id: usize) {
        let state = std::mem::replace(&mut self.instances[id].state, State::InProgress);
        let State::Unchecked(decl, targs) = state else { unreachable!("checked twice") };
        if self.is_abstract(decl) {
            return;
        }
        let env: Vec<_> = self.tparams(decl).into_iter().zip(targs).collect();
        let user = self.instances[id].user;
        let caller = (std::mem::replace(&mut self.f, Frame::new(VOID)), std::mem::replace(&mut self.user, user), self.checking.replace(id));
        let name = if recording() { self.instances[id].name.clone() } else { String::new() };
        let checked = timed("check a function", |_| name, || self.within(self.decls[decl].module, env.clone(), |c| c.function_body(decl)));
        (self.f, self.user, self.checking) = caller;
        self.instances[id].state = match checked {
            Ok(function) => {
                self.name_written(Of::Instance(id));
                State::Done(Box::new(function))
            }
            Err(mut e) => {
                if !env.is_empty() && !env.iter().all(|(_, t)| self.types.is_abstract(*t)) {
                    let named = env.iter().filter(|(n, _)| n.text() != FUNCTION && !n.text().starts_with(amy_ast::symbol::TYPE_OF));
                    let with: Vec<_> = named.map(|(n, t)| format!("{n} = {}", self.show(*t))).collect();
                    let with = if with.is_empty() { String::new() } else { format!(" with {}", with.join(", ")) };
                    e.msg += &format!(" (in `{}`{with})", self.name(decl));
                }
                if self.decls[decl].lends && e.note.is_none() && !self.modules[self.decls[decl].module].standard {
                    e.note = Some((user, "this call is there to change what the function returns"));
                }
                // The library is right, so what it was called with or for is not.
                if (!env.is_empty() || self.decls[decl].lends) && self.modules[self.decls[decl].module].standard && user != Span::default() {
                    e.span = user;
                }
                self.errors.push(e);
                State::Failed
            }
        };
    }

    fn function_body(&mut self, decl: usize) -> Res<Function> {
        let Decl { func, lends, .. } = self.decls[decl];
        let targs: Vec<_> = self.targs.iter().map(|(_, t)| *t).collect();
        self.f.lends = lends.then_some(func.params.len());
        self.f.fails = self.can_fail(decl, &targs);
        let fails = self.f.fails;
        let types = self.declared_params(decl)?;
        self.f.ret = match func.ret {
            Some(t) => self.returned_ty(t)?,
            None if !func.returns_value => VOID,
            None => self.types.var(false),
        };
        let lent = if lends { Some(self.lent(self.f.ret)) } else { None };
        self.f.ret = lent.map_or(self.f.ret, |(ret, _)| ret);
        if fails && self.f.ret == NEVER {
            self.mistake(func.span, "a function that can fail may return, so its result cannot be `never`")?;
        }
        let mut params = Vec::new();
        for (p, ty) in func.params.iter().zip(types) {
            let mode = match lent {
                Some((_, part)) if p.mode == Mode::Borrow && self.lends_from(ty, part)? => Mode::Mut,
                _ => self.mode(p, ty),
            };
            let (wanted, ty) = (ty, self.passed(ty, mode));
            let binding = match p.mode {
                Mode::Own => Binding::Let,
                Mode::Mut => Binding::Fixed,
                Mode::Borrow => Binding::Const,
            };
            if mode != p.mode && func.exported && !lends {
                let how = if p.ty.is_none() { format!("`mut {}(...)`", func.name) } else { format!("`mut {}`", p.name) };
                self.errors.push(Diag::new(p.span, format!("`{}` changes `{}`, and others can call it, so it has to say so: {how}", func.name, p.name)));
            }
            let local = self.declare(p.name, ty, binding, p.span);
            if p.ty.is_some() {
                self.introduce(local, p.at);
            }
            params.push(local);
            // One for any type at all, as `own input: I = 0`, says what the type is if nothing else does.
            let open = matches!(p.ty, Some(TyExpr { kind: TyKind::Name(name, _), .. }) if func.tparams.iter().any(|p| p.name == name));
            if let Some(default) = p.default.filter(|value| !open && !matches!(self.ast().exprs[*value].kind, ExprKind::Arrow(_))) {
                // A name in it is that of a constant: a call cannot see the other parameters or anything else here.
                if let Expr { kind: ExprKind::Ident(name), span } = self.ast().exprs[default]
                    && name.text() != amy_ast::symbol::CALLER
                    && (self.local(name).is_some() || !matches!(self.lookup(name), Some(Item::Const(_))))
                {
                    return err(span, format!("a default can be a constant, and `{name}` is none"));
                }
                // Each call checks it again, but a mistake should show without one.
                self.value(default, wanted)?;
            }
        }
        let code = self.block(func.body.expect("extern functions have no instances"), func.span)?;
        if code.ty != NEVER && !self.types.unify(self.f.ret, VOID) {
            let ret = self.show(self.f.ret);
            self.mistake(func.span, format!("`{}` must return {ret} on every path", func.name))?;
        }
        let function = self.finish(Some(decl), params, code)?;
        // A type parameter can stand for a borrow that may be null, so the result can be one without a word about it.
        if func.ret.is_none() && self.types.borrows(function.ret) {
            return err(func.span, format!("`{}` returns a borrow, and has to say so: `: {}`", func.name, self.show(function.ret)));
        }
        Ok(Function { fails, ..function })
    }

    fn declared_params(&mut self, decl: usize) -> Res<Vec<Ty>> {
        let Decl { func, owner, .. } = self.decls[decl];
        let mut functions = self.targs.iter().filter(|(n, _)| n.text() == FUNCTION).map(|(_, t)| *t).collect::<Vec<_>>().into_iter();
        let mut types = Vec::new();
        for p in &func.params {
            types.push(match (p.ty, owner) {
                (Some(t), _) if p.takes_function() => match functions.next() {
                    Some(closure) => closure,
                    None => return err(t.span, "extern functions cannot take functions"),
                },
                (Some(t), _) => self.ty(t)?,
                (None, Owner::Extend(e)) => self.ty(e.target)?,
                (None, Owner::Struct(id)) => {
                    let n = self.structs[id].decl.tparams.len();
                    let args = self.targs[..n].iter().map(|(_, t)| *t).collect();
                    self.types.add(T::Struct(id, args))
                }
                (None, Owner::None) => unreachable!("only `this` may omit its type"),
            });
        }
        Ok(types)
    }

    /// The type an argument travels as. Borrowing a scalar copies it, which is cheaper than
    /// pointing to it.
    fn passed(&mut self, ty: Ty, mode: Mode) -> Ty {
        match mode {
            Mode::Mut => self.types.add(T::Mut(ty)),
            Mode::Own => ty,
            Mode::Borrow => match *self.types.kind(ty) {
                T::Closure(id, _) if self.closures[id].exclusive() => self.types.add(T::Mut(ty)),
                T::Struct(..) | T::Fixed(..) | T::Option(_) | T::Union(..) | T::Closure(..) | T::Function(..) => self.types.add(T::Ref(ty)),
                _ => ty,
            },
        }
    }

    /// Whether a function can fail with these type arguments. With `throws E`, that depends on what is passed to it.
    fn can_fail(&self, decl: usize, targs: &[Ty]) -> bool {
        let func = self.decls[decl].func;
        let never = |name| {
            let at = self.tparams(decl).iter().position(|n| *n == name);
            at.is_some_and(|at| self.types.head(targs[at]) == NEVER)
        };
        func.fails && !func.error.is_some_and(never)
    }

    fn signature(&mut self, id: usize, targs: &[Ty]) -> Res<Rc<Parameters>> {
        if let Some(known) = self.signatures.get(&id) {
            return Ok(known.clone());
        }
        let signature = Rc::new(self.new_signature(id, targs)?);
        // Without type arguments, it is the same for every call.
        if targs.is_empty() {
            self.signatures.insert(id, signature.clone());
        }
        Ok(signature)
    }

    fn new_signature(&mut self, id: usize, targs: &[Ty]) -> Res<Parameters> {
        let Decl { func, module, .. } = self.decls[id];
        let env = self.tparams(id).into_iter().zip(targs.iter().copied()).collect();
        self.within(module, env, |c| {
            let ret = match func.ret {
                Some(t) => Some(c.returned_ty(t)?),
                None if func.returns_value => None,
                None => Some(VOID),
            };
            let mut functions = Vec::new();
            for p in &func.params {
                if let (true, Some(TyExpr { kind: TyKind::Fn(signature), span })) = (p.takes_function(), p.ty) {
                    let how = if c.work(id) == Some(Work::Starts) { Use::Task } else { Use::Passed };
                    let mut function = c.fn_type(signature, span, how)?;
                    if how == Use::Passed && ret == Some(function.ret) && matches!(c.types.kind(function.ret), T::Var(_)) {
                        function.how = Use::Any;
                    }
                    functions.push(function);
                }
            }
            Ok(Parameters { types: c.declared_params(id)?, functions, ret })
        })
    }

    /// The return type of a function that does not declare one, found by checking its body.
    fn inferred_return(&mut self, id: usize, targs: &[Ty], span: Span) -> Res<Ty> {
        if self.endless.is_some() {
            return Ok(NEVER);
        }
        let targs = self.solved(targs, id, span)?;
        for t in &targs {
            self.complete(*t, span)?;
        }
        let instance = self.instance(id, targs, span);
        if matches!(self.instances[instance].state, State::Unchecked(..)) {
            self.function(instance);
        }
        match &self.instances[instance].state {
            State::Done(function) => Ok(function.ret),
            State::InProgress => {
                let name = self.decls[id].func.name;
                err(span, format!("`{name}` calls itself, so it needs an explicit return type"))
            }
            // It has been reported already. `never` fits anywhere, so callers add no noise.
            _ => Ok(NEVER),
        }
    }

    /// Type arguments with nothing left to infer.
    fn solved(&mut self, targs: &[Ty], decl: usize, span: Span) -> Res<Vec<Ty>> {
        let targs: Vec<_> = targs.iter().map(|t| self.types.resolve(*t)).collect();
        for (i, t) in targs.iter().enumerate() {
            if self.types.has_vars(*t) {
                let (param, Decl { func, owner, .. }) = (self.tparams(decl)[i], self.decls[decl]);
                let how = match owner {
                    Owner::Struct(ARRAY) => "give the array a type, as in `const xs: i64[] = []`".into(),
                    // Those of a struct have no place in the call of its method.
                    Owner::Struct(id) if func.tparams.iter().all(|own| own.name != param) => {
                        format!("say what the result is, as in `const name: {}<...> = ...`", self.structs[id].decl.name)
                    }
                    _ => format!("write it out, as in `{}<...>(...)`", func.name),
                };
                return err(span, format!("cannot infer `{param}`; {how}"));
            }
        }
        let Decl { func, owner, module, .. } = self.decls[decl];
        for (param, t) in self.written_tparams(owner, func).zip(&targs) {
            self.require_methods(param, module, *t, span)?;
        }
        Ok(targs)
    }

    /// Registers an extern function.
    fn external(&mut self, decl: usize) -> Res<()> {
        let signature = self.signature(decl, &[])?;
        let ret = signature.ret.expect("extern functions have no body to return from");
        let func = self.decls[decl].func;
        let by_value = signature.types.iter().zip(&func.params).filter(|(_, p)| p.mode != Mode::Mut).map(|(t, _)| *t);
        // C gets a struct of its own, and not where this one is.
        let params = func.params.iter().zip(&signature.types).map(|(p, t)| if p.mode != Mode::Mut && self.is_for_c(*t) { *t } else { self.passed(*t, p.mode) }).collect();
        self.extern_ids.insert(decl, self.externs.len());
        // The standard library knows when it waits, and what only takes and returns fractions is mathematics. One that takes
        // nothing is not: it would always return the same, and asks for something such as the time.
        let standard = self.modules[self.decls[decl].module].standard;
        let mathematics = !func.params.is_empty() && by_value.chain([ret]).all(|t| self.types.is_float(t));
        let name = func.symbol.text();
        let quiet = MEMORY.contains(&name) || SPECIAL_NAMES.contains(&name) || QUIET.iter().any(|group| group.contains(&name));
        self.externs.push(Extern {
            name: func.symbol,
            params,
            ret,
            variadic: func.variadic,
            noticeable: !standard && !mathematics && !quiet,
            pure: standard && mathematics,
            inward: reach::is_inward(standard, mathematics, name),
            module: self.decls[decl].module,
        });
        // Whoever calls it finds it above, and has nothing to add to what is wrong here.
        self.require_types_for_c(func, &signature.types, ret)?;
        signature.types.iter().chain([&ret]).try_for_each(|t| self.complete(*t, func.span))
    }

    /// Solves the remaining type variables and validates what depended on them.
    fn finish(&mut self, decl: Option<usize>, params: Vec<L>, mut code: E) -> Res<Function> {
        let mut locals = std::mem::take(&mut self.f.locals);
        for local in &mut locals {
            local.ty = self.types.resolve(local.ty);
            let checked = self.can_be_stored(local.ty, local.span).and_then(|()| self.complete(local.ty, local.span));
            self.go_on(checked, ())?;
        }
        let ret = self.types.resolve(self.f.ret);
        let checked = self.complete(ret, code.span).and_then(|()| self.resolve(&mut code));
        self.go_on(checked, ())?;
        self.note_written(decl, &params, ret, &locals, &code);
        self.borrow_items(&mut locals, &mut code);
        // Who owns what does not change what anything is.
        let locals = if self.question.is_some() { locals } else { timed("own", |_| String::new(), || self.own(decl, &params, locals, &mut code))? };
        Ok(Function { params, ret, locals, code, fails: false, repeats: false })
    }

    fn resolve(&mut self, e: &mut E) -> Res<()> {
        // Arguments before the call: one with a bad type must not instantiate the callee.
        let mut result = Ok(());
        e.each_mut(&mut |child| {
            if result.is_ok() {
                let resolved = self.resolve(child);
                result = self.go_on(resolved, ());
            }
        });
        result?;
        stop_early(e);
        e.ty = self.types.resolve(e.ty);
        self.complete(e.ty, e.span)?;
        if matches!(&e.k, K::Items(items) if items.is_empty()) && self.types.has_vars(e.ty) {
            return err(e.span, "nothing says what is in this array; give it a type, as in `const xs: i64[] = []`");
        }
        if let K::Constant(id) = e.k {
            e.k = self.constant_as(id, e.ty)?;
            return Ok(());
        }
        if let K::Int(n) = e.k {
            let (min, max) = self.types.int_range(e.ty);
            if n < min || n > max {
                return err(e.span, format!("{n} does not fit in {}", self.show(e.ty)));
            }
        }
        if let K::Closure(captures) = &mut e.k {
            self.finish_closure(e.ty, captures)?;
        }
        if let K::ForC(_, arrow) = &mut e.k {
            arrow.clear();
        }
        if let K::Intrinsic(_, ty, _) = &mut e.k {
            *ty = self.types.resolve(*ty);
            self.complete(*ty, e.span)?;
        }
        if let K::Call(callee, args) = &mut e.k
            && let Callee::Pending(pending) = callee
        {
            let Pending { decl, targs } = &mut **pending;
            if let Some((test, run)) = self.test && *decl == test {
                *callee = Callee::Fn(run);
                args.extend(self.test_code(args[1].ty, args[1].span)?);
                return Ok(());
            }
            let targs = self.solved(targs, *decl, e.span)?;
            self.check_cleanup(*decl, &targs, e.span)?;
            self.check_start(*decl, &targs, e.span)?;
            let instance = self.instance(*decl, targs, e.span);
            if let Some(work) = self.work(*decl) {
                self.works.insert(instance, work);
            }
            if self.checking == Some(instance) {
                self.recursive.insert(instance);
            }
            *callee = Callee::Fn(instance);
            if self.instances.len() > MAX_INSTANCES || self.instances.len() > MANY_INSTANCES && self.grows(instance) {
                self.endless.get_or_insert(self.errors.len());
                return err(e.span, "this generic call keeps creating new types without end");
            }
        }
        Ok(())
    }

    // ---- types ----

    fn show(&self, t: Ty) -> String {
        let name = |t: &T| match t {
            T::Struct(id, _) if self.structs[*id].decl.interface => {
                let of = self.targs.iter().find(|(_, ty)| self.types.kind(*ty) == t).map(|(name, _)| *name);
                of.unwrap_or(self.structs[*id].decl.name).to_string()
            }
            T::Struct(id, _) => self.structs[*id].decl.name.to_string(),
            T::Union(id, _) => self.unions[*id].0.name.to_string(),
            T::Enum(id) => self.enums[*id].name.to_string(),
            _ => unreachable!("only these have names of their own"),
        };
        self.types.show(t, &name)
    }

    fn returned_ty(&mut self, t: TyExpr) -> Res<Ty> {
        let types = &self.ast().types;
        match t.kind {
            TyKind::Ref(inner) => {
                let inner = self.ty(types[inner])?;
                Ok(self.types.add(T::Ref(inner)))
            }
            TyKind::Null(inner) if matches!(types[inner].kind, TyKind::Ref(_)) => {
                let inner = self.returned_ty(types[inner])?;
                let returned = self.types.option(inner);
                Ok(self.without_borrowed_number(returned))
            }
            _ => self.ty(t),
        }
    }

    /// The type of a field in a `ref struct`. Numbers are copied, as for a parameter, and everything else is borrowed.
    fn borrowed_ty(&mut self, t: TyExpr) -> Res<Ty> {
        // `T` is borrowed even if it stands for a number, or the struct would change once that is known.
        let open = matches!(t.kind, TyKind::Name(name, _) if self.targs.iter().any(|(param, _)| *param == name));
        if let TyKind::Null(inner) = t.kind {
            let inner = self.borrowed_ty(self.ast().types[inner])?;
            return Ok(self.types.option(inner));
        }
        let ty = self.ty(t)?;
        let copied = !matches!(self.types.kind(ty), T::Struct(..) | T::Fixed(..) | T::Union(..)) || self.types.borrows(ty);
        Ok(if copied && !open { ty } else { self.types.add(T::Ref(ty)) })
    }

    /// `ref T | null` is `i64 | null` if `T` is `i64`: a number is copied, and nobody can tell.
    fn without_borrowed_number(&mut self, t: Ty) -> Ty {
        let Some(T::Ref(inner)) = self.types.nullable(t).map(|t| self.types.kind(t).clone()) else { return t };
        if self.types.is_int_var(inner) {
            self.types.resolve(inner);
        }
        let inner = self.types.head(inner);
        if matches!(self.types.kind(inner), T::Struct(..) | T::Fixed(..) | T::Option(_) | T::Union(..) | T::Closure(..) | T::Function(..) | T::Var(_)) { t } else { self.types.option(inner) }
    }

    fn ty(&mut self, t: TyExpr) -> Res<Ty> {
        if self.question.is_none() {
            return self.ty_kind(t);
        }
        self.look_at_type(t);
        let ty = self.ty_kind(t);
        self.go_on(ty, NEVER)
    }

    /// Checks how many parts a tuple has.
    fn require_few(&self, parts: usize, span: Span) -> Res<()> {
        if parts > PARTS.len() { err(span, format!("a tuple has at most {} parts; use a struct, where each has a name", PARTS.len())) } else { Ok(()) }
    }

    fn ty_kind(&mut self, t: TyExpr) -> Res<Ty> {
        let (name, args) = match t.kind {
            TyKind::Name(name, args) => (name, args),
            TyKind::Array(item) => {
                let item = self.ty(self.ast().types[item])?;
                return Ok(self.types.array(item));
            }
            TyKind::Tuple(parts) => {
                self.require_few(parts.ids().len(), t.span)?;
                let parts = parts.ids().map(|part| self.ty(self.ast().types[part])).collect::<Res<_>>()?;
                return Ok(self.types.add(T::Struct(TUPLE, parts)));
            }
            TyKind::Fixed(item, length) => {
                if !(1..=MAX_FIXED).contains(&length) {
                    return err(t.span, format!("an array of a fixed length has 1 to {MAX_FIXED} items; use `[]` for others"));
                }
                let item = self.ty(self.ast().types[item])?;
                return Ok(self.types.add(T::Fixed(item, length)));
            }
            TyKind::Null(inner) => {
                let inner = self.ty(self.ast().types[inner])?;
                return Ok(self.types.option(inner));
            }
            TyKind::Ref(_) => return err(t.span, "`ref` describes what a function returns and nothing else"),
            TyKind::Own(_) | TyKind::Mut(_) => unreachable!("only parsed in the type of a function"),
            TyKind::ForC(signature, null) => return self.function_for_c(signature, null),
            TyKind::Fn(signature) => {
                if self.ast().signatures[signature].error.is_some() {
                    return err(t.span, "only a parameter without `mut` and `own` can be a function that throws; one that is kept has to handle its errors");
                }
                let signature = self.fn_type(signature, t.span, Use::Kept)?;
                return Ok(self.kept_ty(&signature));
            }
        };
        let args = args.ids().map(|a| self.ty(self.ast().types[a])).collect::<Res<Vec<_>>>()?;
        let param = self.targs.iter().find(|(n, _)| *n == name).map(|(_, t)| *t);
        let plain = param.or_else(|| self.named.get(&name).copied());
        if let (Some(ty), true) = (plain, args.is_empty()) {
            return Ok(ty);
        }
        let wanted = match (plain, self.lookup(name)) {
            (Some(_), _) => 0,
            _ if name.text() == "Ptr" => 1,
            (None, Some(Item::Struct(id))) => self.structs[id].decl.tparams.len(),
            (None, Some(Item::Union(id))) => self.unions[id].0.tparams.len(),
            (None, Some(Item::Enum(_))) => 0,
            _ => {
                let import = library_module(name.text()).map_or(String::new(), |module| format!("; it is in the library: `import {{ {name} }} from \"{module}\"`"));
                return err(t.span, format!("unknown type `{name}`{import}"));
            }
        };
        if args.len() != wanted {
            return err(t.span, format!("`{name}` {}", takes(wanted, "type argument", args.len())));
        }
        if name.text() == "Ptr" {
            return Ok(self.types.add(T::Ptr(args[0])));
        }
        match (plain, self.lookup(name)) {
            (Some(ty), _) => Ok(ty),
            (None, Some(Item::Struct(id))) => {
                self.require_writable(id, t.span)?;
                if self.structs[id].decl.interface {
                    return err(t.span, format!("`{name}` is an interface, and no type of its own; use it for a type parameter, as in `<T extends {name}>`, or list the types, as in `type Either = A | B`"));
                }
                Ok(self.types.add(T::Struct(id, args)))
            }
            // `type Id = i64` is another name for a type, and no type of its own.
            (None, Some(Item::Union(id))) if let (Union { members: only, tparams, .. }, module) = self.unions[id] && only.len() == 1 => {
                if self.naming.contains(&id) {
                    return err(t.span, format!("`{name}` is another name for a type that needs `{name}` itself; use a struct for a type that contains itself"));
                }
                self.naming.push(id);
                let env = tparams.iter().map(|p| p.name).zip(args).collect();
                let ty = self.within(module, env, |c| c.ty(only[0]));
                self.naming.pop();
                ty
            }
            (None, Some(Item::Union(id))) => Ok(self.types.add(T::Union(id, args))),
            (None, Some(Item::Enum(id))) => Ok(self.types.add(T::Enum(id))),
            _ => unreachable!("handled above"),
        }
    }

    /// Names and types of the fields of a struct or the members of a choice; none for other types.
    fn fields(&mut self, t: Ty) -> Res<Fields> {
        if let Some(fields) = self.shapes.fields.get(&t) {
            return Ok(fields.clone());
        }
        let member = Name::new("(member)");
        let (args, module, tparams, fields) = match self.types.kind(t).clone() {
            T::Struct(TUPLE, parts) => return Ok(PARTS.iter().map(|name| Name::new(name)).zip(parts).collect()),
            T::Struct(id, args) => {
                let Group { decl, module, .. } = self.structs[id];
                (args, module, &decl.tparams, decl.fields.iter().map(|field| (field.name, field.ty)).collect::<Vec<_>>())
            }
            T::Union(id, args) => {
                let (decl, module) = self.unions[id];
                (args, module, &decl.tparams, decl.members.iter().map(|t| (member, *t)).collect())
            }
            T::Option(inner) => return Ok(Arc::new([(member, inner)])),
            T::Fixed(item, _) => return Ok(Arc::new([(member, item)])),
            _ => return Ok(Arc::new([])),
        };
        let env = tparams.iter().map(|p| p.name).zip(args).collect();
        let borrows = self.types.borrows(t);
        let fields = self.within(module, env, |c| {
            fields.into_iter().map(|(name, t)| Ok((name, if borrows { c.borrowed_ty(t)? } else { c.ty(t)? }))).collect::<Res<Vec<_>>>()
        })?;
        Ok(fields.into())
    }

    /// Records what every type reachable from a solved one is made of.
    fn complete(&mut self, t: Ty, span: Span) -> Res<()> {
        if self.completed.get(t.index()) == Some(&true) {
            return Ok(());
        }
        let (mut found, mut new) = (vec![t], Vec::new());
        let recorded = self.record(&mut found, &mut new, span);
        // A lone type is either plain or was checked when it was first recorded.
        if found.len() == 1 {
            return recorded;
        }
        let circles = self.contain_themselves(&found);
        let recursive: Vec<_> = found.iter().filter(|t| matches!(self.types.kind(**t), T::Struct(..)) && circles.contains(t)).copied().collect();
        if recorded.is_ok() && let Some(t) = recursive.iter().find(|t| self.types.borrows(**t)) {
            return err(span, format!("`{}` contains itself, which takes memory of its own, and a `ref struct` has none", self.show(*t)));
        }
        self.shapes.recursive.extend(recursive);
        // In the order found, so a cycle is reported on the type that led into it.
        let infinite = if circles.is_empty() { circles } else { self.contain_themselves(&found) };
        let infinite: Vec<_> = found.iter().filter(|t| infinite.contains(t)).copied().collect();
        self.shapes.endless.extend(&infinite);
        // Only now, since what is recorded stays so, and whatever holds it has to find out that it has no end.
        recorded?;
        // What it is made of is recorded all the same, so whatever holds one finds it here.
        let mut seen = Set::default();
        let inside = |t: &&Ty| found.iter().any(|of| of == *t || self.contains_once(*of, **t, &mut seen));
        if let Some(t) = infinite.first().or_else(|| self.shapes.endless.iter().find(inside)) {
            let at = match self.types.kind(*t) {
                T::Struct(id, args) if args.is_empty() => self.structs[*id].decl.span,
                T::Union(id, args) if args.is_empty() => self.unions[*id].0.span,
                _ => span,
            };
            return err(at, format!("`{}` contains itself, so it would have infinite size", self.show(*t)));
        }
        let too_large = |t: &&Ty| matches!(self.types.kind(**t), T::Fixed(..)) && layout::size(&self.types, &self.shapes, **t) > MAX_FIXED;
        if let Some(t) = found.iter().find(too_large) {
            // A light task has four times as much stack.
            return err(span, format!("{} takes more than 64 KiB, too much for a stack; use an array with `[]`", self.show(*t)));
        }
        for t in found {
            self.shapes.settle(t, &self.types);
            // What a closure uses is not known before the function around it is done.
            if !matches!(self.types.kind(t), T::Closure(..)) {
                if self.completed.len() <= t.index() {
                    self.completed.resize(t.index() + 1, false);
                }
                self.completed[t.index()] = true;
            }
        }
        for t in new {
            if let T::Struct(id, targs) = self.types.kind(t).clone() {
                self.check_defaults(id, &targs)?;
            }
        }
        Ok(())
    }

    /// Records what each type in `found` is made of, and adds that to `found` as well. `new` gets those that were not recorded yet.
    fn record(&mut self, found: &mut Vec<Ty>, new: &mut Vec<Ty>, span: Span) -> Res<()> {
        let mut next = 0;
        while let Some(&t) = found.get(next) {
            next += 1;
            if self.shapes.fields.contains_key(&t) {
                continue;
            }
            if self.types.depth(t) > MAX_TYPE_DEPTH || self.shapes.fields.len() > MAX_INSTANCES {
                self.endless.get_or_insert(self.errors.len());
                // A function that only calls another one is a new type each time, which that other one is not.
                let inner = if let T::Ref(inner) | T::Mut(inner) = *self.types.kind(t) { inner } else { t };
                let calls = if let T::Closure(id, _) = self.types.kind(inner) { self.closures[*id].calls } else { None };
                let hint = match calls {
                    Some(name) if name.text() == GIVE => "; a generator that goes through itself has to hand on the values with `yield*`, unchanged".into(),
                    Some(name) => format!("; pass `{name}` itself"),
                    None => format!(", such as {}", self.show(t)),
                };
                return err(span, format!("this keeps creating larger types without end{hint}"));
            }
            if let T::Struct(MAP, args) = self.types.kind(t)
                && let key = args[0]
                && let Some(why) = self.unfit(key, Need::Key, &mut Vec::new())?
            {
                return err(span, format!("{} cannot be the key of a map: {why}", self.show(key)));
            }
            if !matches!(self.types.kind(t), T::Struct(..) | T::Fixed(..) | T::Option(_) | T::Union(..)) {
                found.extend(self.types.kind(t).parts());
                continue;
            }
            let fields = self.fields(t)?;
            if self.is_for_c(t) {
                self.require_fields_for_c(t, &fields)?;
                self.shapes.for_c.insert(t);
            }
            for part in fields.iter().map(|(_, field)| field).chain(self.types.kind(t).parts()) {
                // Without a field for it, as for the error of a task that cannot fail, nothing is stored.
                if ![NEVER, VOID].contains(part) || fields.iter().any(|(_, field)| self.types.mentions(*field, *part)) {
                    self.can_be_stored(*part, span)?;
                }
                if self.types.borrows(*part) && !self.types.borrows(t) {
                    return err(span, self.only_borrows(*part));
                }
                found.push(*part);
            }
            if self.types.is_union(t)
                && let Some((_, twice)) = fields.iter().enumerate().find_map(|(i, f)| fields[..i].contains(f).then_some(f))
            {
                return err(span, format!("{} can be {} in two ways, so nothing could tell which", self.show(t), self.show(*twice)));
            }
            self.shapes.fields.insert(t, fields);
            if let T::Struct(id, targs) = self.types.kind(t).clone() {
                let Group { decl, module, .. } = self.structs[id];
                for (param, t) in decl.tparams.iter().zip(targs) {
                    self.require_methods(param, module, t, span)?;
                }
            }
            // What is still open is reported where the value is made. Its `drop` would only lead to all that this calls.
            if let T::Struct(id, targs) = self.types.kind(t).clone()
                && !self.types.has_vars(t)
                && let Some(drop) = self.find_method(self.structs[id].methods.clone(), Name::new("drop"))
            {
                if self.types.borrows(t) {
                    return err(self.decls[drop].func.span, "a `ref struct` owns nothing, so it has nothing to drop");
                }
                let function = self.instance(drop, targs, span);
                self.shapes.drops.insert(t, function);
            }
            new.push(t);
        }
        Ok(())
    }

    /// Why nothing can keep a value of type `t`, which is a `ref struct`: a borrow in there would not be noticed.
    fn only_borrows(&self, t: Ty) -> String {
        format!("a {} only borrows, so it can be a variable, a parameter or a result, but nothing can keep it", self.show(t))
    }

    /// Checks that a variable, a field or an array item can have this type.
    fn can_be_stored(&self, t: Ty, span: Span) -> Res<()> {
        // `never` is also what a function returns that failed to check, which is reported already.
        if t == VOID || (t == NEVER && self.errors.is_empty()) {
            return err(span, format!("nothing can hold a value of type `{}`, because there is none", self.show(t)));
        }
        Ok(())
    }

    /// Which of these types, and of all that they store, store a value of their own type other than in a box. One walk finds all of them, as
    /// Tarjan did for the circles of a graph. It leaves out what is complete, since that only stores what is complete too.
    fn contain_themselves(&self, types: &[Ty]) -> Set<Ty> {
        /// What `low` is for a type whose circle is complete.
        const DONE: usize = usize::MAX;
        // After a mistake, something complete can store what is not.
        let is_done = |t: Ty| self.errors.is_empty() && self.completed.get(t.index()) == Some(&true);
        let mut circles = Set::default();
        // `low` has for each type, in the order they were met, the first one that it is known to lead back to.
        let (mut met, mut low, mut open, mut path) = (Map::default(), Vec::new(), Vec::new(), Vec::new());
        for root in types {
            let mut next = Some(*root).filter(|t| !met.contains_key(t) && !is_done(*t));
            loop {
                if let Some(t) = next.take() {
                    met.insert(t, low.len());
                    path.push((t, low.len(), open.len(), self.shapes.fields.get(&t).map_or(&[][..], |fields| fields), self.types.is_choice(t)));
                    low.push(low.len());
                    open.push(t);
                }
                let Some((t, at, first, fields, choice)) = path.last_mut() else { break };
                if let Some(((_, field), rest)) = fields.split_first() {
                    *fields = rest;
                    if is_done(*field) || (*choice && self.shapes.recursive.contains(field)) {
                        continue;
                    }
                    if field == t {
                        circles.insert(*t);
                    }
                    match met.get(field) {
                        Some(other) => low[*at] = low[*at].min(low[*other]),
                        None => next = Some(*field),
                    }
                    continue;
                }
                let (at, first) = (*at, *first);
                path.pop();
                if low[at] == at {
                    if open.len() - first > 1 {
                        circles.extend(&open[first..]);
                    }
                    for t in open.drain(first..) {
                        low[met[&t]] = DONE;
                    }
                }
                if let Some((_, parent, ..)) = path.last() {
                    low[*parent] = low[*parent].min(low[at]);
                }
            }
        }
        circles
    }

    /// Whether a value of type `outer` stores a value of type `inner`, other than in a box.
    fn contains_once(&self, outer: Ty, inner: Ty, seen: &mut Set<Ty>) -> bool {
        seen.clear();
        self.contains(outer, inner, seen)
    }

    fn contains(&self, outer: Ty, inner: Ty, seen: &mut Set<Ty>) -> bool {
        let Some(fields) = self.shapes.fields.get(&outer) else { return false };
        let choice = self.types.is_choice(outer);
        fields.iter().filter(|(_, t)| !choice || !self.shapes.recursive.contains(t)).any(|(_, t)| {
            *t == inner || (seen.insert(*t) && self.contains(*t, inner, seen))
        })
    }

    /// Converts `e` to `want`, allowing only conversions that keep the exact value.
    fn coerce(&mut self, mut e: E, want: Ty) -> Res<E> {
        if e.ty == NEVER || self.types.unify(e.ty, want) {
            return Ok(e);
        }
        if let T::Closure(..) = self.types.kind(want) {
            return err(e.span, "functions cannot be compared, and a choice between two needs a type, as in `const f: (x: i64) => i64 = ...`");
        }
        if let T::Closure(..) = self.types.kind(e.ty) {
            return self.keep_named(e, want);
        }
        if matches!((&e.k, self.types.kind(want)), (K::Null, T::Ptr(_) | T::Option(_))) {
            e.ty = want;
            return Ok(e);
        }
        if let Some(inner) = self.types.nullable(want) {
            let span = e.span;
            let value = self.coerce(e, inner)?;
            return Ok(node(K::Choice(0, value.into()), want, span));
        }
        if self.types.is_union(want) {
            let (i, span) = (self.member_for(&e, want)?, e.span);
            let member = self.fields(want)?[i].1;
            let value = self.coerce(e, member)?;
            return Ok(node(K::Choice(i, value.into()), want, span));
        }
        if let (K::Str(text), true) = (&e.k, self.types.head(want) == U8) {
            if let [byte] = text.text().as_bytes() {
                return Ok(node(K::Int(*byte as i128), U8, e.span));
            }
            return err(e.span, "only a text of one byte can stand for a `u8`");
        }
        if let (K::Int(n), true) = (&e.k, self.types.is_float(want)) {
            e.k = K::Float(*n as f64);
            e.ty = want;
            return Ok(e);
        }
        if self.types.widens(e.ty, want) {
            let span = e.span;
            return Ok(node(K::Cast(e.into()), want, span));
        }
        if self.types.borrows(e.ty) && !self.types.is_borrow(e.ty) && matches!(self.types.kind(want), T::Var(_)) {
            return err(e.span, self.only_borrows(e.ty));
        }
        let numeric = |t| self.types.is_int(t) || self.types.is_float(t);
        let hint = if self.types.is_float(e.ty) && matches!(self.types.kind(want), T::Var(_)) {
            "; write the whole number as `0.0` if it is a `0`"
        } else if numeric(e.ty) && numeric(want) {
            "; convert it with `as`"
        } else if self.types.is_union(e.ty) && self.fields(e.ty)?.iter().any(|(_, member)| *member == want) {
            "; find out with `instanceof` or `switch` first"
        } else {
            ""
        };
        self.mistake(e.span, format!("expected {}, found {}{hint}", self.show(want), self.show(e.ty)))?;
        Ok(node(K::Void, NEVER, e.span))
    }

    /// The member of a union that a value becomes: the one of its own type, or else the only one it can be converted to.
    fn member_for(&mut self, e: &E, union: Ty) -> Res<usize> {
        let members = self.fields(union)?;
        // As everywhere, a whole number is an `i64` if nothing else is said.
        let own = if self.types.is_int_var(e.ty) { I64 } else { self.types.head(e.ty) };
        if let Some(i) = members.iter().position(|(_, member)| *member == own) {
            return Ok(i);
        }
        let mut fitting = Vec::new();
        for (i, (_, member)) in members.iter().enumerate() {
            if self.leaves(*member)?.into_iter().any(|leaf| self.fits(e, leaf)) {
                fitting.push(i);
            }
        }
        match fitting[..] {
            [i] => Ok(i),
            [] => err(e.span, format!("expected {}, found {}", self.show(union), self.show(e.ty))),
            [a, b, ..] => {
                let [a, b] = [a, b].map(|i| self.show(members[i].1));
                err(e.span, format!("this could become {a} or {b}; say which, as in `... as {a}`"))
            }
        }
    }

    /// The members of a union, with those of a union among them in its place. Any other type is its own only one.
    fn leaves(&mut self, t: Ty) -> Res<Vec<Ty>> {
        let (mut all, mut next) = (vec![t], 0);
        // One that contains itself is refused elsewhere, but could be looked at here before.
        while next < all.len().min(MAX_LEAVES) {
            if self.types.is_union(all[next]) {
                for (_, member) in self.fields(all[next])?.iter() {
                    if !all.contains(member) {
                        all.push(*member);
                    }
                }
            }
            next += 1;
        }
        all.retain(|t| !self.types.is_union(*t));
        Ok(all)
    }

    /// Whether `coerce` can turn `e` into a `want`, which is no union.
    fn fits(&mut self, e: &E, want: Ty) -> bool {
        self.types.can_unify(e.ty, want) || self.types.widens(e.ty, want)
            || matches!(e.k, K::Int(_)) && self.types.is_float(want)
            || self.types.nullable(want).is_some_and(|inner| e.ty == NULL || self.fits(e, inner))
    }

    /// Brings two operands to a common type. If a union is wanted, they can be different members of it.
    fn join_as(&mut self, a: E, b: E, hint: Option<Ty>) -> Res<(E, E)> {
        match hint {
            Some(want) if a.ty != b.ty && self.types.is_union(self.types.payload(want)) => {
                // Where a borrow is returned, the hint does not say that it can be null.
                let null = [a.ty, b.ty].contains(&NULL) && self.types.nullable(want).is_none();
                if null { self.join(a, b) } else { Ok((self.coerce(a, want)?, self.coerce(b, want)?)) }
            }
            Some(want) if self.types.head(want) == U8 && matches!((&a.k, &b.k), (K::Str(_), K::Str(_))) => {
                Ok((self.coerce(a, want)?, self.coerce(b, want)?))
            }
            _ => self.join(a, b),
        }
    }

    /// Brings two operands to a common type.
    fn join(&mut self, a: E, b: E) -> Res<(E, E)> {
        let nullable = |t| self.types.nullable(t).is_some() || matches!(self.types.kind(t), T::Ptr(_));
        let want = match (a.ty, b.ty) {
            (NULL, t) | (t, NULL) if t != NULL && t != NEVER && !nullable(t) => self.types.option(t),
            (t, NEVER) | (NULL | NEVER, t) => t,
            // Text of one byte may stand for it, wherever it is written.
            (_, U8) if matches!(a.k, K::Str(_)) => U8,
            (t, u) if self.types.widens(t, u) || (nullable(u) && !nullable(t)) => u,
            (t, _) => t,
        };
        Ok((self.coerce(a, want)?, self.coerce(b, want)?))
    }
}
