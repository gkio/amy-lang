use rayon::prelude::*;
use std::io::Write;
struct P { file: usize, start: usize }
fn annotate(text: &str, name: &str, ps: &[P]) -> String {
    use annotate_snippets::{AnnotationKind, Level, Renderer, Snippet};
    let r = Renderer::plain();
    let mut out = String::new();
    // Rust's own renderer gets only the lines around, since it goes over all it gets.
    let starts: Vec<usize> = std::iter::once(0).chain(memlines(text)).collect();
    for p in ps {
        let line = starts.partition_point(|&s| s <= p.start) - 1;
        let first = line.saturating_sub(2);
        let from = starts[first];
        let to = starts.get(line + 4).copied().unwrap_or(text.len());
        let report = &[Level::ERROR.primary_title("This value is never used after it was set").id("no-unused-vars")
            .element(Snippet::source(&text[from..to]).line_start(first + 1).path(name).fold(false)
                .annotation(AnnotationKind::Primary.span(p.start - from..p.start + 5 - from).label("declared here")))
            .element(Level::HELP.message("delete it"))];
        out.push_str(&r.render(report).to_string());
        out.push('\n');
    }
    out
}
fn memlines(t: &str) -> impl Iterator<Item = usize> + '_ { t.bytes().enumerate().filter(|x| x.1 == b'\n').map(|x| x.0 + 1) }
fn codespan(text: &str, name: &str, ps: &[P]) -> String {
    use codespan_reporting::{diagnostic::{Diagnostic, Label}, files::SimpleFile, term};
    let file = SimpleFile::new(name, text);
    let mut config = term::Config::default();
    config.before_label_lines = 2; config.after_label_lines = 2;
    let mut w: Vec<u8> = Vec::new();
    for p in ps {
        let d = Diagnostic::error().with_code("no-unused-vars").with_message("This value is never used after it was set")
            .with_labels(vec![Label::primary((), p.start..p.start + 5).with_message("declared here")]).with_notes(vec!["help: delete it".into()]);
        term::emit_to_io_write(&mut w, &config, &file, &d).unwrap();
    }
    String::from_utf8(w).unwrap()
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (folder, kind, threads) = (&a[1], &a[2], &a[3]);
    rayon::ThreadPoolBuilder::new().num_threads(threads.parse().unwrap()).build_global().unwrap();
    let mut ps: Vec<P> = (0..100000usize).map(|i| { let k = i * 7919 % 100000; P { file: k % 1000, start: k / 1000 * 230 + 13 } }).collect();
    let begin = std::time::Instant::now();
    ps.sort_by_key(|p| (p.file, p.start));
    let groups: Vec<&[P]> = ps.chunk_by(|a, b| a.file == b.file).collect();
    let mut o = std::io::stdout().lock();
    for batch in groups.chunks(41) {
        let texts: Vec<String> = batch.par_iter().map(|g| {
            let name = format!("{folder}/f{}.ts", g[0].file);
            let text = std::fs::read_to_string(&name).unwrap();
            if kind == "annotate" { annotate(&text, &name, g) } else { codespan(&text, &name, g) }
        }).collect();
        for t in texts { o.write_all(t.as_bytes()).unwrap(); }
    }
    eprintln!("shown {} ms", begin.elapsed().as_millis());
}
