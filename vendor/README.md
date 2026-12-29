# Vendored code

| Folder | Source | Revision | License |
|---|---|---|---|
| `leyline` | https://github.com/signalsandsorcery/leyline-audio-graph | `64874aac5a2197cb7ba3806234623cb512cdc665` (0.6.0, 13 December 2026), git tree `16bedeb206883cdafb45451587c5619a805ea861` | MIT |

- Only `.github` and `docs/images` are left out. The files are unmodified, except for the fixes in the next table.
- Only `crates/engine` may use Leyline, and no Leyline type may appear in its public interface. See [decision 0001](../docs/decisions/0001-audio-graph.md).
- An upgrade is its own change: read the difference, update this table, and run `just check`, which runs every fixture on both engines.
- A local fix goes in its own commit and is listed here.

| Fix | Files | Why |
|---|---|---|
| `Control::room` says how many more sends there is room for | `control.rs`, `params.rs` | A key has to go to two engines or to neither, and Leyline only says that it is full once it is asked to send. |
