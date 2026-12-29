# 0002: Where plugins run

**Status:** proposed, 24 December 2026. The owner decides. Until then we build on it, because it is what `docs/PRODUCT.md` already assumes.

**Proposal:** run plugins in processes of their own, and wait for them within the same buffer. Put neighboring plugins on a track together in one process, and let a musician give any plugin its own. Keep running inside the host as an option.

## Why

The two reasons against it were that editors might not fit in our window and that it might cost too much time. On macOS neither holds.

- **Editors stay inline.** Seven of the owner's plugins ran in another process and showed inside a scrolling Rune window, live and usable. Killing one left an empty slot and the host ran on. The evidence is in [the experiment's findings](../../spikes/remote-editor/FINDINGS.md), which built on [an earlier one inside the host](../../spikes/rune-vst3-editor/FINDINGS.md). The owner confirmed by hand that pressing, sliding and letting go on a menu works in Serum 2. It relies on two private Core Animation calls in the plugin's process. If macOS ever breaks them, an editor falls back to a window of its own.
- **It adds no latency.** The host asks and is answered within one buffer, so there is nothing to compensate.
- **A crash or a hang never reaches the song.** It costs one buffer some time, and after that the plugin isn't waited for.

## What we measured

Pretend plugins in real processes, asked from the real callback of a Mac mini's built-in output (Apple M2 Pro, macOS 27.0.1, 256 frames at 48 kHz, so 5,333 µs each). Two runs of about 550 callbacks for each line. Every answer was checked, none was wrong and no callback was missed.

```sh
cd spikes/plugin-isolation
cargo run --release
```

| Microseconds spent in a callback | Middle | Worst |
|---|---:|---:|
| 1 process | 9 to 69 | 141 |
| 8 in a chain, each hearing the one before | 429 | 648 |
| 8 side by side, all asked before any is waited for | 97 | 144 |
| 32 side by side | 228 | 293 |
| 16 that each work 100 µs, inside the host | 1,601 | 1,602 |
| The same 16, side by side in processes | 543 | 644 |
| 8 in a chain, while 12 threads keep the computer busy | 46 | 562 |
| 8 side by side, one killed | 90 | 2,518 |
| 8 side by side, one hangs | 91 | 2,509 |

Waking a sleeping process takes about 50 µs, and less when the processor is already awake. That is why the busy computer was faster.

## What follows for the design

1. **Ask every track before waiting for any.** One at a time, 64 tracks would spend about 3.5 ms of a 5.3 ms buffer only on waking (worked out from the chain above, not measured). Our engine runs one device after another today, so it has to learn to do this first.
2. **One process for a run of plugins on a track.** That is one wake instead of eight. A crash then takes its neighbors with it for a moment, and they come back without the one that crashed.
3. **Waiting has a limit that depends on the buffer.** The experiment gave up after 2 ms, which would already be too long for 64 frames. After that the track is silent, and the plugin is not waited for until it answers again.
4. **Small buffers are the case for running inside the host.** Waking costs the same however short the buffer is. At 64 frames the chain of 8 would take about a third of it (worked out, not measured).
5. **Whatever a plugin's process sends or shares is untrusted input.** It can be wrong by accident as easily as on purpose. Check every number before using it as an index, end every text, match every reply to what was asked, and share memory that the other side can't shrink, because reading past its end would stop the host. The editor experiment does none of this and is not a base to build on.

## Real plugins

Measured on 25 December 2026 on the same Mac with `cargo run --release -p rack --example installed`: all 47 CLAP plugins on it, four at a time, two seconds each in blocks of 256 frames.

- All 47 started, took sound or notes, and could be set up again from what they remembered. 40 made sound. Of the other seven, six are FabFilter's, and those whose windows we opened say that their trial is over. The seventh has no sounds of its own.
- Starting took 11 to 669 ms, and usually under 50.
- A block, asked and answered across processes, took 5 to 507 µs in the middle case. That includes the plugin's own work.
- Editors ran in a window of their own process, without private calls: Pro-C 2, One, Simplon, Vital, Cutline and Kindred. Vital counts pixels where it should count points.

Then all 225 VST3 files on it, the same way, in three parts at once.

- 206 can be opened. Of the other 19, eleven are made for Intel processors only, five MeldaProduction plugins need a library of theirs that is not installed here, and three wait for their copy protection to be activated. Each is named with its reason, and none stopped anything else.
- The 206 hold 209 plugins, 69 of them instruments. All 209 took sound or notes and could be set up again from what they remembered. 169 made sound. The other 40 are samplers with nothing loaded, makers of notes rather than sound, and plugins that want a license.
- Reading a file took 117 ms in the middle case and 4.2 s at worst. Starting a plugin took 138 ms in the middle case, 654 ms or less for nine in ten, and 4.2 s at worst.
- A block took 43 µs in the middle case, 226 µs or less for nine in ten, and 513 µs at worst.
- 32 remember themselves in different words each time they are asked, though nothing changed. So a different state doesn't mean that somebody turned a knob.
- Editors that opened and were looked at: Serum 2, Kontakt 7, Massive X and ShaperBox 2.
- In the real program, a song with Serum 2, Pro-C 2 and Ozone 10 as VST3 on one track played on without a gap.

## Many plugins

Measured on 25 December 2026 on the same Mac, through our own engine, with `cargo run --release -p rack --example many`. Our test plugin does next to nothing, so this is what the processes themselves cost, with everything around them. Each track is our bass and then its plugins. The computer was busy compiling (a load of 30 on 12 cores), and playing had realtime scheduling, as it has with a sound card. Three seconds for each number.

| Plugins | 64 frames | 128 | 256 | 512 | At most, of 64 frames |
|---|---:|---:|---:|---:|---:|
| 32, two on each of 16 tracks | 11% | 7% | 5% | 4% | 19% |
| 64, two on each of 32 | 21% | 14% | 10% | 7% | 32% |
| 128, four on each of 32 | 37% | 25% | 18% | 12% | 53% |

- That is about 4 µs for each plugin at 64 frames, far less than the 50 it takes to wake a process that sleeps, because while one is waited for the others wake up.
- [Ardour's argument](https://ardour.org/plugins-in-process.html) against this has 384 plugins at 64 frames. We couldn't measure that: starting them took longer than the time we gave it on the busy computer. If it goes on like this they would need more time than there is at 64 frames, and about three quarters of it at 128. One process for a run of plugins (2) is what would change that.
- A process takes 7 MB of its own.

### Plugins that are too slow

Measured on the same day and computer with `cargo run --release -p rack --example stalled`. Eight tracks play through stand-ins, some of which take 20 ms for every block. A second for each number, with realtime scheduling, and how long the longest of the buffers took.

| Slow | 64 frames before | 64 after | 256 before | 256 after |
|---|---:|---:|---:|---:|
| 1 of 8 | 62% | 62% | 56% | 57% |
| 2 of 8 | 114% | 81% | 105% | 78% |
| 4 of 8 | 212% | 81% | 202% | 78% |
| 8 of 8 | 410% | 81% | 398% | 78% |

Before, each was waited for up to half a buffer, one after the other. So two slow plugins on different tracks made everything break up: with all eight, 186 of 187 buffers were late. Now waiting ends for all of them after three quarters of a buffer, and none was. One that hangs for good costs that once, because it isn't asked again.

Until this was measured, only the first plugin of every chain ran beside the others. The engine followed one track to its end, waiting at each plugin, before it went on to the next one. Now the chains move on together, and a test holds that.

Not done yet: one process for a run of plugins on a track (2), inline editors, and running inside the host as an option (4).

## A save just after loading on macOS

On 27 December 2026 two [worker tests](../../crates/plugin-worker/tests/rack/main.rs)
failed intermittently when run together with `cargo test --locked --workspace
--test rack`. One song had a warning on saving a plugin without state. In
another the warning came before news that a plugin had hung. Both reports
were there.

**Measured.** One worker took 564 ms to start AppKit after reporting ready,
with no editor open. Its state arrived after 544 ms. A save waits up to
500 ms. Deferring AppKit until an editor opens brought the two saves in
that run to 5 and 6 ms. Putting the old call back made the plugin without
state take 519 ms to answer. These were individual runs under load.

Only the open editor now keeps the application. The worker still runs
the system timers without one. **Tested** with the two formats of our
test plugin. The effect on third-party plugins and the first opening of
an editor remains **unknown**.

## Not known

- Windows and Linux: neither the audio cost nor the editors.
- Laptops on battery, and longer than a few seconds.
- A physical mouse and keyboard in these windows. They were opened and looked at, not used.
- What Apple's audio workgroups would save. The experiment asked for realtime scheduling and nothing more.
