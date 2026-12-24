# amyusage

What Claude Code and Codex used and cost, read from the logs they keep on this computer (`~/.claude`, `~/.codex`). It counts as
[ccusage](https://github.com/ccusage/ccusage) does, and sends nothing anywhere.

```sh
amy build apps/usage/main.amy -o ~/.local/bin/amyusage
amyusage --line      # $12.30 today, $48.10 this week, $140 this month
amyusage --json      # every day by project and model, Claude's blocks of five hours, and the sessions
```

It needs [zstd](https://github.com/facebook/zstd), because Codex compresses old logs. From Homebrew, build with
`LIBRARY_PATH=/opt/homebrew/lib`. Only tried on macOS.

- What it has read is kept in `~/.cache/amyusage`, so the next run reads only what is new.
- Claude Code deletes its logs after 30 days, unless `cleanupPeriodDays` in its settings says otherwise. Days that are gone are not counted.
- The prices are in [`prices.amy`](prices.amy). `unpriced` in the JSON names the models that are missing there.
