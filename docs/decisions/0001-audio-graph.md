# 0001: Which audio graph to build on

**Status:** accepted by the owner, 24 December 2026.

**Decision:** adopt [Leyline](https://github.com/signalsandsorcery/leyline-audio-graph) as the live audio graph, behind our own interface, vendored at a fixed revision. Keep our timing package as the authority on time and our renderer as the reference that judges it.

## Why

Leyline meets the timing contract on everything we ran, and it already has the hard parts our kernel lacks: changing the graph while it plays, carrying device state across, fades, and handing plans to the audio thread without locks. Its weakness is its age, not its behavior. Vendoring it behind our interface limits what that can cost us.

## What we ran

Leyline 0.6.0 at `64874aa`, on macOS with Apple Silicon and Rust 1.100.1. The adapter and tests are in [spikes/leyline-comparison](../../spikes/leyline-comparison).

```sh
cd spikes/leyline-comparison
cargo test --locked                           # native
cargo test --locked --target wasm32-wasip1    # WebAssembly under Node
cargo run --locked --release --example speed  # compare the three paths
```

| Question | Result |
|---|---|
| Does the section 11 fixture land on its exact frames? | Yes, at nine block sizes and 20 random block patterns, natively and in WebAssembly |
| Does it agree with our compiler? | Yes, on 300 random graphs: every arrival, and every source occurrence |
| Can one device have different latency for notes and audio? | Not directly. Declared as one latency, they arrive 412 frames apart. With a do-nothing node that declares the difference, they arrive together, and a path that needs only the notes doesn't wait. |
| Can a device tell where it is in the song? | With our history, yes. `frame + lead − total latency` is the source occurrence. |
| Can we check a plan before it plays? | Yes. Each device's lead is known as soon as a plan is published, and matched our compiler on every graph. |
| Does a latency change lose or repeat notes? | No. 643 notes arrived once each, in order. After latency shrank by 250 frames, notes already in flight kept their old times for about 300 frames and no longer matched the audio. Leyline counted 35 of them as held back. |
| Are feedback and too much latency refused? | Yes, with a clear error, while the old graph keeps playing |
| Do its own tests pass here? | Yes: 454 passed, 6 ignored. We left out one file that needs a sibling repository, and didn't run its concurrency models. |

Overhead for 1,000 trivial devices in 128-frame blocks at 48 kHz, as a share of the time available:

| Graph | Our kernel, median | Leyline, median | Leyline, 99.9% |
|---|---:|---:|---:|
| Chain of 1,000 | 6.5% | 3.4% | 8.0% |
| 999 into one | 6.2% | 3.6% | 5.3% |
| 999 into one, each padded differently | 6.6% | 6.5% | 15.2% |

This is one run on one machine, driven offline. It shows the overhead is acceptable. It says nothing about dropouts on a live device.

## What it doesn't do

- **Split a block at a loop.** A device sees one run of frames even when its song position jumps partway through. Our adapter has to cut it.
- **Give a lead to devices that reach no output**, such as a meter on its own. They need a silent connection to one.
- **Run in parallel.** It keeps the information needed to, but doesn't yet.
- **Connect a device's events to another's parameters.** The receiving device has to read them as events.

## The risk

- The project is four weeks old, with 52 commits from one contributor and six minor versions so far. Its interface will change, and it could stop.
- If it does, we own about 21,500 lines, with roughly 300 uses of `unsafe` in a library that runs on the audio thread. Its authors check these with concurrency models and Miri. We haven't.
- It's MIT licensed, so we may vendor and change it.

## Options

| | For | Against |
|---|---|---|
| **Adopt behind our interface** (chosen) | Skips months of difficult concurrency work, already meets the contract, and can be swapped out | A young dependency we may end up maintaining |
| **Grow our own kernel** | Small, and we understand all of it | We would have to write and verify live graph changes, state transfer, fades and lock-free hand-over ourselves |
| **Fork now** | Full control | Takes on the maintenance before we know we need to |

## What follows

1. Vendor it at a revision we have read, and record it in [vendor/README.md](../../vendor/README.md). Upgrades are their own change.
2. No Leyline type appears outside the engine package.
3. Every fixture runs on both engines, and any difference blocks a merge.
4. Before a plan plays, compare its leads with our checker and refuse it if they differ.
5. Run its concurrency models and Miri ourselves before the first live audio.

We should reopen this if it can't meet a new fixture without changes to its core, if parallel rendering becomes necessary first, or if an upgrade breaks the contract.

## What adopting it showed

Added after the live engine was built on it, 24 December 2026.

- **It fits.** Every engine test runs on Leyline and on our reference, with the same results. That covers the fixture, 300 random graphs, loops, nudges and scheduling, and rendering without touching the heap. No change to Leyline was needed.
- **Its concurrency models pass here**, 18 of 18, and fail when we build in three of its own deliberate bugs.
- **Miri finds no undefined behaviour** in the 196 tests we ran under it: the whole library and the suites for state, delays and resets. We ran both before the first live audio.
- **It holds up live.** See [Playing live](../timing.md#playing-live).
- **Our adapter cancels its speed advantage.** With a thousand devices in 128-frame blocks, the live engine takes 12.5% of the time available, against 3.4% for Leyline alone and 11.4% for our reference. Differently padded inputs take 19%. The adapter copies sound in and out, and works out the exact beat for every device. `cargo run --release -p engine --example speed` measures it.
- **The first bug was ours.** The adapter dropped notes silently when a slow route's queue was full. Leyline's own queue reported it correctly.

## Revisited on 26 December 2026

Parallel rendering now matters. We can [keep the live processor on
the audio thread](0007-live-processors.md) and use helpers offline
without changing the graph library. The decision to use Leyline stands.

## Rechecked on 27 December 2026

The old comparison passed a single tempo where the
transport takes a map. The speed example omitted the wait field,
and its two paths did different work. The reference mixed stereo
and the library mixed mono. The old table describes the earlier test.

The commands above now use the
[pinned copy](../../vendor/README.md) instead of a second checkout.
The [comparison](../../spikes/leyline-comparison/tests/comparison.rs)
passed all eight tests natively and in WebAssembly. They include the
shared timing fixture at nine fixed block sizes and 20 other block
patterns, 300 graph seeds, different delays for notes and sound,
a change of latency, and a rejected plan while playing.

The [example](../../spikes/leyline-comparison/examples/speed.rs)
now runs the live adapter too. Send a different constant to each
side and add half of each input. At the end the chain has to yield
`[1, −0.5]` and both fans `[250.25, −125.125]`. These are the
settled last samples. Omitting the right channel deliberately failed
this check. The fixtures above test positions throughout playback.

**Measured on one M4 Max.** Rust 1.100.1, release, 48 kHz. Drop the
first 300 of 3,000 calls of 128 frames. For each column take the
median of the five run medians, in microseconds.

| 1,000 devices | Reference | Live adapter | Library alone |
| --- | ---: | ---: | ---: |
| Chain | 282.5 | 280.2 | 107.7 |
| 999 into one | 269.6 | 296.3 | 116.4 |
| 999 with different delays into one | 369.8 | 702.5 | 391.8 |

On the last graph the live 99.9th percentile ranged from 1.87 to
3.46 ms. A block lasts 2.67 ms. The experiment uses a simulated
clock, trivial devices and a fixed order. It includes scheduling
noise and leaves out the sound card. The direct library path omits
the adapter's event and transport work.

**Keep the decision.** Measure the delayed inputs and adapter
separately before changing ownership. A faster raw graph alone
cannot recover a processor stranded on a helper. Reconsider sharing
live work only with the [stalled helper test and fallback](0007-live-processors.md#when-to-share-live-work-again).
