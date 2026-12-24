//! Where machine code comes from, as debug metadata of LLVM. Only `amy profile` asks for it. It reads back which line,
//! function and hidden operation an address belongs to, also after LLVM built functions into each other.
use amy_ast::intern::Map;
use amy_common::source::{Position, Sources, Span};
use std::fmt::Write;

/// What the names of files begin with that are not the program's: those of the standard library, and `GENERATED`. No
/// path of a file that the program imports looks like this, since those end in `.amy` and have no such folder.
pub const STANDARD: &str = "amy:";
/// Stands for the file of functions that no one wrote, such as those that drop values.
pub const GENERATED: &str = "amy:generated";

/// The first numbers of nodes belong to `amy_codegen`, which needs one for some loops.
const UNIT: usize = 10_000_000;
const SIGNATURE: usize = UNIT + 1;
const FILE: usize = UNIT + 2;
const FLAGS: usize = UNIT + 3;

pub struct Debug<'a> {
    sources: &'a Sources,
    nodes: String,
    next: usize,
    files: Map<String, usize>,
    /// For a scope, line and column.
    locations: Map<(usize, u32, u32), usize>,
    /// For a function that has code of another file in it, such as the default of a parameter.
    blocks: Map<(usize, usize), usize>,
    /// The function being generated, and its file.
    function: (usize, usize),
}

impl<'a> Debug<'a> {
    pub fn new(sources: &'a Sources) -> Self {
        // Version 4 has one fixed form for what version 5 has several for.
        let nodes = format!(
            "\n!llvm.dbg.cu = !{{!{UNIT}}}
!llvm.module.flags = !{{!{FLAGS}, !{}}}
!{FLAGS} = !{{i32 7, !\"Dwarf Version\", i32 4}}
!{} = !{{i32 2, !\"Debug Info Version\", i32 3}}
!{UNIT} = distinct !DICompileUnit(language: DW_LANG_C99, file: !{FILE}, producer: \"amy\", isOptimized: true, runtimeVersion: 0, emissionKind: FullDebug, nameTableKind: None)
!{SIGNATURE} = !DISubroutineType(types: !{{null}})
!{FILE} = !DIFile(filename: \"{GENERATED}\", directory: \"\")\n",
            FLAGS + 1,
            FLAGS + 1
        );
        let files = [(GENERATED.to_string(), FILE)].into_iter().collect();
        Debug { sources, nodes, next: FLAGS + 2, files, locations: Map::default(), blocks: Map::default(), function: (0, FILE) }
    }

    /// Adds everything to the module that says so. Functions that no one described yet, such as `main`, are described
    /// as well: of code that LLVM builds into one that is not, it forgets where it came from.
    pub fn finish(mut self, ir: &str) -> String {
        let mut whole = String::with_capacity(ir.len() + self.nodes.len());
        let mut calls: Option<String> = None;
        for line in ir.lines() {
            whole.push_str(line);
            if line == "}" {
                calls = None;
            } else if let Some(at) = &calls
                && (line.starts_with("  call ") || line.contains(" = call "))
            {
                whole.push_str(at);
            } else if line.starts_with("define ") && line.ends_with(" {") && !line.contains(" !dbg !") {
                let name = line.split_once('@').expect("each function has a name").1;
                let name = name.strip_prefix('"').map_or_else(|| name.split('(').next(), |quoted| quoted.split('"').next()).unwrap_or_default();
                whole.pop();
                write!(whole, "{} {{", self.function(name, name, None).trim_start()).expect("a String takes everything");
                calls = Some(self.at(None));
            }
            whole.push('\n');
        }
        whole + &self.nodes
    }

    fn node(&mut self, content: std::fmt::Arguments) -> usize {
        writeln!(self.nodes, "!{} = {content}", self.next).expect("a String takes everything");
        self.next += 1;
        self.next - 1
    }

    /// The file, line and column where `span` starts.
    fn place(&mut self, span: Span) -> (usize, u32, u32) {
        let Position { path, row, column } = self.sources.position(span);
        let name = if self.sources.is_standard(span) { format!("{STANDARD}{path}") } else { path.into() };
        let file = match self.files.get(&name) {
            Some(file) => *file,
            None => {
                let file = self.node(format_args!("!DIFile(filename: \"{}\", directory: \"\")", escaped(&name)));
                self.files.insert(name, file);
                file
            }
        };
        (file, row as u32, column as u32)
    }

    /// Goes on to another function, and returns what its definition has to say. One without a place was not written by
    /// anybody.
    pub fn function(&mut self, name: &str, symbol: &str, place: Option<Span>) -> String {
        let (file, line) = match place {
            Some(span) => {
                let (file, line, _) = self.place(span);
                (file, line)
            }
            None => (FILE, 0),
        };
        let (name, symbol) = (escaped(name), escaped(symbol.trim_matches(['@', '"'])));
        let function = self.node(format_args!("distinct !DISubprogram(name: \"{name}\", linkageName: \"{symbol}\", scope: !{file}, file: !{file}, line: {line}, type: !{SIGNATURE}, scopeLine: {line}, spFlags: DISPFlagLocalToUnit | DISPFlagDefinition | DISPFlagOptimized, unit: !{UNIT})"));
        self.function = (function, file);
        format!(" !dbg !{function}")
    }

    /// What an instruction has to say that comes from `span`, or from the function as a whole.
    pub fn at(&mut self, span: Option<Span>) -> String {
        let (function, own) = self.function;
        let (mut scope, mut line, mut column) = (function, 0, 0);
        if let Some(span) = span {
            let (file, l, c) = self.place(span);
            (line, column) = (l, c.min(u16::MAX as u32));
            if file != own {
                scope = match self.blocks.get(&(function, file)) {
                    Some(block) => *block,
                    None => {
                        let block = self.node(format_args!("!DILexicalBlockFile(scope: !{function}, file: !{file}, discriminator: 0)"));
                        self.blocks.insert((function, file), block);
                        block
                    }
                };
            }
        }
        let location = match self.locations.get(&(scope, line, column)) {
            Some(location) => *location,
            None => {
                let location = self.node(format_args!("!DILocation(line: {line}, column: {column}, scope: !{scope})"));
                self.locations.insert((scope, line, column), location);
                location
            }
        };
        format!(", !dbg !{location}")
    }
}

/// Text between quotes in LLVM IR.
fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'"' | b'\\' | 0..=31 | 127.. => write!(escaped, "\\{byte:02X}").expect("a String takes everything"),
            _ => escaped.push(byte as char),
        }
    }
    escaped
}
