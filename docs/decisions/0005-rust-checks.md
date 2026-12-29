# Rust checks that hold the boundaries

26 December 2026. Use the compiler, rustfmt, Cargo and Clippy from
[one stable release](../../rust-toolchain.toml). The editor and the build
use Rust 2024 and its formatting style. Keep the rules in the workspace.
A contributor can run the same checks in any editor.

## Running them

For one package use `cargo clippy -p engine --all-targets -- -D warnings`.
Use `cargo fmt` to format and `just fix` for Clippy's automatic fixes
as well. Review the diff. Only run the latter on work you intend to
change. For a new development machine use rustup, Python 3.11 or later,
just and the pinned solver in [AGENTS.md](../../AGENTS.md). Install the
versions of the other tools used for this change with these commands.

```sh
cargo install --locked --version '=1.14.1' cargo-shear
cargo install --locked --version '=0.9.154' cargo-nextest
cargo install --locked --version '=0.22.3' cargo-deny
cargo install --locked --version '=1.33.1' zizmor
```

| Command | What it checks |
| --- | --- |
| `just boundaries` | The package graph, private publication setting and lint inheritance |
| `cargo lint` | All native targets, including examples and tests, with all features |
| `cargo lint-safe` | Forbid unsafe Rust in the shipping libraries and programs outside OS and plugin code |
| `just rustdoc` | Build our documentation, including private items, with warnings denied |
| `just lint` | All of the above, formatting, source length, review age, workflow analysis and unused dependencies |
| `just wasm` | Check and lint the engine for browsers, then lint and test the portable packages under WASI |
| `just check` | All local gates, including the native tests, timing references, proofs and dependency policy |

Run `cargo test --workspace --locked` as well when checking
interactions between tests. It shares a process among the tests in
each binary, as CI does. On 27 December a macOS run stopped with
eleven tests waiting on one file lock. The holder was still reading
from a pipe after Cargo had exited. A running test worker held the
other end, confirmed by matching the pipe ends with `lsof`. The
[test helper](../../crates/plugin-worker/tests/common/mod.rs) now
collects output in an unlinked file. It builds the test plugin once
per process with Cargo. Nextest gives each test a process but sets
the same [run identifier](https://nexte.st/docs/configuration/env-vars/)
for all of them. Under the existing lock, publish a complete copy before
recording its hash and the run that built it. A new run, missing copy or
unreadable record goes back to Cargo. Two overlapping runs may replace
each other's record and build again. Each scenario owns its directory
and [waits for the
last catalog write](../../crates/plugin-worker/tests/rack/folder.rs)
before removing it.

[Cargo aliases](../../.cargo/config.toml) keep local and CI commands
together. Set `-D warnings` explicitly on the Clippy commands. With
Cargo 1.100.1 we observed that `CARGO_BUILD_WARNINGS=deny` alone could
return success for warnings with JSON output.

Nextest starts a fresh process for each test. Under WASI each one
loads its WebAssembly binary into Node. In the [test profile](../../Cargo.toml)
keep line tables for source locations and leave full type information
out of these repeated loads. Use `CARGO_PROFILE_TEST_DEBUG=2` to inspect
variables in a debugger. Development and release builds are unchanged.
Optimize the parts of Rune that redraw the window, the JSON reader
and the code that renders and checks audio in both test suites.

`just check` shows totals, slow tests, leaks and failures. Set
`NEXTEST_STATUS_LEVEL=pass` to see every test. The native and WASI
builds run side by side. If other work shares the computer, try
`CARGO_BUILD_JOBS=4 NEXTEST_TEST_THREADS=4 JUST_JOBS=1 just check`.
That runs one recipe at a time with up to four build jobs or tests.
Reuse a target directory across edits in one worktree. Use a separate
one for each concurrent build. `just wasm` uses the `wasm` directory
under `CARGO_TARGET_DIR`, which defaults to `target`.

On hosted runners, build the native and WASI tests without incremental
state or debug information. Linux ran out of disk while linking the
workspace with line tables. A backtrace can lose file and line numbers
in CI. Local builds keep them. For the hosted tests, pass
[`--config .cargo/ci.toml`](../../.cargo/ci.toml) to Cargo. Give each
crate one code generation unit.
Debug assertions, overflow checks and test inputs stay the same.

On Linux and Windows, run the `desktop` and `headless` tests together
while a second runner checks the whole workspace and tests every other
package. This builds some libraries twice. New packages join the second
runner by default. Keep the extra plugin message tests there too, with
the standalone worker's JSON features.

On macOS keep `host`, `plugin-worker` and `test-plugin` with `desktop`
and `headless`. Moving the host or the worker can change the features
of `objc2-foundation`. Separating the test plugin from the worker can
change `clack-extensions`. Both jobs compare the features of each
package they build with the whole workspace before testing. Each
job still has fifteen minutes.

At `c481f210f6` on Apple silicon, the two lists from `cargo test`
with the CI settings and `-- --list` matched the workspace by test
name and binary. The first group ran 1,952 tests and the second
ran 1,379, with no overlap or omissions across 176 targets including
13 documentation targets. The five standalone worker checks also
passed. Moving each of the three packages above back to the other
group in turn made the feature check fail.

When changing the split, compare the features with
`cargo tree --locked --target <triple> --format '{p} {f}'` and check the
test names by binary, including documentation tests.

Reuse compiled dependencies on native and WebAssembly runners. Key them by test group,
system, architecture, toolchain, lockfile, manifests and Cargo settings.
On a miss, run the whole job cold. Before the cache action saves a
successful build, `cargo clean --locked --workspace -p leyline` removes
our packages and the vendored graph. For WebAssembly, name both targets
when cleaning. Save only the dependency build directories, including
the host tools for cross compilation. The workspace, including the test
plugin, builds afresh on every run.

Even the browser check resolves the workspace's pinned Rune revision.
Reuse its bare repository from [Cargo's Git cache](https://doc.rust-lang.org/cargo/guide/cargo-home.html)
on the same system and lockfile. Cargo still makes its own checkout.
Save one copy per system, in the package boundaries job on Linux and
the timing kernel job on macOS and Windows. Other jobs can restore it.
Keep the cargo-shear executable in a separate directory keyed by system,
architecture, version, toolchain and Cargo settings. On a miss build it
from the pinned release with its lockfile. Check its version and run it
on every revision.

Give the cold build and the tests time in the same job. On Windows
the first test started 24 minutes into a 30-minute job. On Linux the
30 minutes ran out before the standalone plugin checks. In WebAssembly
the saved-song renders were still running at 15 minutes. Keep every
test in its usual binary. With `--no-fail-fast`, a failing native
binary still fails the job and Cargo runs the remaining binaries too.

The two WebAssembly targets answer different questions. Checking
the engine for `wasm32-unknown-unknown` catches dependencies on
desktop services. For `wasm32-wasip1`, [Node](../../scripts/run-wasi.mjs)
supplies the clock and console through the WebAssembly System Interface
(WASI). The same Rust tests can then [compare both engines and the
export](../../crates/headless/tests/frozen/main.rs) against fixed
fingerprints before and after saving. This leaves out the window, audio
hardware and native plugins. The desktop app runs without Node. Use
`--no-capture` in CI so a panic reaches the log before WASI aborts.

### Sharing a computer

When builds compete for memory, use `just check-limited 4`. The
[argument](https://just.systems/man/en/attributes.html) defaults to
four. It sets `CARGO_BUILD_JOBS` for each build and
`NEXTEST_TEST_THREADS` for each nextest suite, then runs `just check`.
Limiting tests alone leaves Cargo free to link many binaries at once.
The native and WebAssembly builds still run side by side. With four
jobs each there can be eight linkers. To run one recipe at a time
as well, use `JUST_JOBS=1 just check-limited 4`.

## Choosing rules

Keep [Clippy's standard and pedantic groups](https://doc.rust-lang.org/clippy/lints.html).
Choose stricter rules individually. Some restriction lints ask for
opposite styles. On each toolchain change, run the candidates on all
targets and try a small deliberate mistake. An exception belongs beside
the code as `#[expect(lint, reason = "...")]`. A stale exception fails.

- Require the safety argument at the unsafe operation. Check raw borrows,
  casts, transmute layouts and volatile operations. Keep local tests free
  to count allocations through their own documented allocator.
- Catch a discarded guard, a lock held over a match, accidental read and
  write ordering, forgotten values and large stack frames. None of these
  can establish that a callback meets its deadline.
- Check the [package graph](../../tools/boundaries.py) from
  [Cargo metadata](https://doc.rust-lang.org/cargo/commands/cargo-metadata.html),
  including renamed, optional, target-specific and build dependencies.
  The song model and the renderer can both use timing. Neither can import
  the other. Only the desktop may use Rune. Examples can depend on more
  than their libraries. Explain a new edge in the change that adds it.
- Use [cargo-shear](https://github.com/Boshen/cargo-shear) in addition to
  [Cargo's manifest checks](https://doc.rust-lang.org/cargo/reference/lints.html).
  It caught an unused test dependency from the plugin worker to headless.
  Keep the test harnesses enabled even for packages with no tests today.
- Keep `cargo deny` for licenses, sources and advisories. The graph check
  covers direct imports between our packages. It does not audit the code
  in a dependency or inspect function calls inside a crate.

## Evidence

Tested on Apple silicon, Rust 1.100.1, plus the browser and WASI lint
targets. The [negative cases](../../tools/test_boundaries.py) include a
renamed renderer in the model, an optional Windows audio driver in the
studio and a test dependency promoted into the host library. All 108
plugin worker tests passed without the unused dependency. At `8e67ade`
the hosted macOS runner passed 2,400 native tests and the five checks
of the standalone worker's messages. Linux and Windows reached the
tests and exposed failures in the fixtures.

Keep exercising [allocator checks](../../crates/studio/tests/heap.rs),
[timing references](../timing.md) and deliberate mutations. A lint cannot
decide whether a missed attack, a busy worker or a file migration is
musically correct.
