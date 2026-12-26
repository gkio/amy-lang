# 100,000 problems in 1,000 files

Compares [`apps/problems`](../../apps/problems) with two renderers in Rust. Results are in [its README](../../apps/problems/README.md#speed).

```sh
python3 files.py /tmp/problems
amy build show.amy -o show && ./show /tmp/problems full 1000000 > out.txt      # folder, format, limit
cargo build --release --manifest-path rust/Cargo.toml
rust/target/release/render /tmp/problems codespan 10 > out.txt                 # or annotate, and the number of threads
```
