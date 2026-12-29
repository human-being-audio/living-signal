# Living Signal

A desktop DAW for electronic music, built around timing that stays right inside the device chain. There is a timing contract, two engines that have to agree, a song model that can be performed, captured and exported without a window, and a first window that plays it live. CLAP and VST3 plugins run in processes of their own and show their own windows, on macOS so far.

## Principles

Read the relevant doc before making a product, interface or security decision. They override generic assumptions about how a DAW, or an app, should work.

- `docs/PRODUCT.md`: what this is, what wins when goals collide, non-goals and open decisions. Read before proposing features, changing behavior or adding a dependency.
- `docs/DESIGN.md`: interface, interaction, vocabulary and accessibility. Read before changing any view, control or string, and for the name of anything user-facing.
- `docs/SECURITY.md`: what we protect, what we trust, and the protections we deliberately leave out. Read before touching plugins, file parsing, recording, the control channel, networking, `unsafe`, CI or packaging.
- `docs/ARCHITECTURE.md`: the early decisions that hurt other DAWs, what we do instead, and what is for ever. Read before changing the song format, or a type that a song, a plugin or a script can see.
- `docs/timing.md`: the timing contract, its scope, and what is proven so far. Read before touching the engine, events, launching, capture, plugin adapters, fixtures or proofs. It wins on anything about time.

Research lives in `docs/research/2026-12-20-daw-architecture-handoff.md`. It holds the timing model, the proof obligations and the first implementation task (section 10). The principle docs win where they disagree with it. Decisions and their evidence are in `docs/decisions/`, and vendored code is listed in `vendor/README.md`.

## Rules

- If a doc doesn't cover your case, say so and propose a change to the doc. Don't guess silently.
- Leave the open decisions in `docs/PRODUCT.md` open. Work to the assumption listed there, and stop to ask where it says undecided.
- Say how each result was established: proven, bounded-checked, tested, measured or unknown. "Compiled" is not "ran".
- Never relax a timing fixture, proof or tolerance to make a check pass.
- Keep expected results independent. A test never computes its answer by calling the code under test.
- Read parts of files, not whole ones. `just outline FILE` says what is on which lines, and `just outline FILE --find NAME` prints one item. Don't print long logs or diffs either: what is read stays in an agent's context, and a full one ends the session. No Rust file in `crates/` has more than 700 lines, which `just lint` checks.
- Test with the settings that the program uses. A test that is kinder than the program proves something else.
- When `just lint` says that a review of the architecture is due, do it before the next feature: `docs/reviews/README.md`.
- Never write an API from memory. Rune, VST3 and CLAP all change, so read the pinned source first.

## Working from a ticket

- Start a change from an issue with a way to check the outcome. Contributors can use a public GitHub issue. Maintainers use a LIV ticket in the relevant Linear project.
- Use a short branch with the ticket number, for example `codex/liv-123-clip-start`. Keep each PR small enough to check one outcome. Push verified commits to the branch at useful checkpoints.
- Include the issue number in the PR title. Link the public issue in the description, or attach the PR to the LIV ticket in Linear. Use a non-closing reference while it is under review. Keep status, priority and merge decisions with the reviewer.
- Say what changed for a player, what was tested on the exact revision and what was left out. Use the [PR template](.github/pull_request_template.md). Distinguish a hosted check that could not start from a failing test.
- Keep private history, logs, file paths and personal addresses out of the public tree. The project's source is under MIT. Retain third-party notices.

## Commands

[The Rust checks](docs/decisions/0005-rust-checks.md) list the development tools and the reason for each gate. The [Python checks](docs/decisions/0006-python-checks.md) use uv, Ruff and ty. Keep workspace lint inheritance and direct dependencies in step with [the package boundaries](tools/boundaries.py).

| Task | Command |
| --- | --- |
| Set up the pinned solver and Python tools (macOS, Linux) | `just setup-python` with uv and Python 3.11 or newer |
| Check the Python lock, format, lints and types offline | `just python` |
| Native Clippy and unsafe code boundaries | `cargo lint`, `cargo lint-safe` |
| Package boundaries and documentation | `just boundaries`, `just rustdoc` |
| Every gate, side by side, before each commit | `just check` |
| The same gates with a worker limit per Cargo build and per nextest suite | `just check-limited 4` |
| Find something in a long file | `just outline FILE`, or with `--find NAME` |
| When the architecture was last reviewed | `just review` |
| One gate | `just lint`, `just proofs`, `just reference`, `just test`, `just wasm`, `just deny` |
| Mutation testing; slow, not part of `check` | `just mutants [args]` |
| Open the window | `just app` |
| Play the jam live in a terminal; `just play demo` performs by itself | `just play` |
| Draw the window to a file, without opening it | `cargo run -p desktop --example stills -- --still late --settle --snap late.png` |
| Show one plugin's window without a song | `cargo run --release -p rack --example editor -- NAME SECONDS` |
| Try every plugin on this computer, silently | `cargo build --release -p plugin-worker && cargo run --release -p rack --example installed` |
| Measure how soon an edit is heard in a large song | `cargo run --release -p host --example edits -- 100` |
| Measure what a long sound costs, silently | `cargo run --release -p studio --example long -- FILE` |
| Measure what each engine costs | `cargo run --release -p engine --example speed` |
| Render the example jam to `target/jam/*.wav` | `cargo run --release -p headless --example jam` |

CI runs the proofs and tests on macOS, Linux and Windows on pull requests and pushes to `main`. Check the [workflow runs](https://github.com/human-being-audio/living-signal/actions/workflows/ci.yml) for the revision in question. It uses `cargo test`, so the tests of one file share a process there and don't with `just test`. `spikes/` holds throwaway experiments that build on their own. Never judge a proof by Z3's exit code, which is 0 whatever it finds.
