# Product Principles

These principles say what Living Signal is, how to settle trade-offs, and what it refuses to become. Read this before proposing features, changing behavior, or adding a dependency.

**Status, December 2026:** the engine and the song model work without a window. A first window plays the Launcher live, takes a MIDI controller, captures, edits notes, the Arrangement and the devices of a track, mixes, undoes, saves, opens and exports. An instrument can be played at any time, whether or not the song plays. CLAP and VST3 plugins play on tracks, each in a process of its own, on macOS so far, and a song can turn their settings. Tracks have sends and go into groups. Clips can play WAV files at [half to double speed](proposals/varispeed.md), forwards or backwards. [Beat anchors](proposals/beat-map.md) let a recording follow tempo changes. [Keep pitch](proposals/stretch.md) lets a player tune it separately. Each cut can have its own [gain](proposals/gain.md) before the devices. MIDI and audio clips can be [edited together](proposals/editing.md) across tracks. Tracks can record an input and play it through their devices, even at rest. [Rack macros](proposals/racks.md#macros) can move several controls on our devices together. General modulation is still to come. "Living Signal" is a working name. The research behind these principles is in the [architecture handoff](research/2026-12-20-daw-architecture-handoff.md); where the two disagree, this file wins.

## What it is

Living Signal is a desktop DAW for making and performing electronic music on macOS, Windows and Linux. A musician can improvise with clips in the Launcher while other tracks keep playing the Arrangement, capture that performance, edit it, and export exactly what was intended.

It exists to get time right all the way down the chain. Lining up the tracks at the master is not enough: a beat-synced gate sitting after 128 ms of lookahead has to open on the audio it is actually receiving, not on wherever the playhead happens to be.

The [project goals](GOALS.md) set the bar for editing, racks, automation, comping and the feel of the instrument.

## The test we design against

> At 174 BPM, a bass runs through 128 ms of lookahead into a beat-synced gate, ducked by a kick on another track. Launch a scene on the next bar, switch oversampling on, record the jam into the Arrangement, then export stems. The notes, sidechain, gate, automation and recorded edits still describe the same performance.

The [design tests](../crates/headless/tests/slice/oversampling.rs) exercise this without a window or sound card. [The full 32 beats](reviews/2026-12-29.md#an-entire-performance) matched at all six buffer sizes. A feature that breaks this isn't finished. Dense bass music at 170–178 BPM is the stress case because its errors are easy to hear. It isn't the only music we serve.

## When principles collide

Protect these in order:

1. **The recorded work.** Takes and projects survive everything else going wrong.
2. **Sound that is already playing.**
3. **Correct timing.**
4. **Low monitoring latency.**
5. **Familiar workflow**, with Ableton Live and Bitwig Studio as references.
6. **More features.**

The second and third should almost never be traded against each other. Refuse or defer the new change, and the running performance stays both audible and in time. If a device fails, lose as little as possible and never the song.

## Principles

### 1. Time is the product
Every device gets the musical time of the audio reaching it. That covers notes, automation, modulation, sidechains, tempo and loop position, and it is exact to the audio frame within the scope that [timing.md](timing.md) declares.

- There is one timing path. Clips, agents, previews and exports never get a looser one.
- Compensate technical latency only. Echo, groove, track offsets, leading silence and deliberate sidechain anticipation are music. Leave them alone.
- Nudging a track moves all of it, including the beat its synced devices follow.
- A feature that bypasses the timing model is a regression, even if the demo sounds fine.

### 2. One performance, two views
Each track has one source at a time: the Arrangement or the Launcher. Track devices, routing, sends and mixer state survive a source switch. Changing the visible view never changes the sound.

### 3. One gesture, one musical event
A scene launch lands on all its tracks at the same moment, or all of them wait for the next grid point that can work and the app says which. It never half-launches. The same goes for editing: one gesture is one undo step, and so is one captured take.

#### Late launches on stage
In the studio, a launch that misses its deadline waits. With 128 ms of lookahead at 174 BPM the deadline is about a third of a beat before the bar you hear, and the next bar is 1.4 seconds later. That is right for writing and may be wrong in front of a crowd.

> **TODO (owner), 5–10 lines.** When a performer hits a scene too late, what should happen on stage?
>
> - **Wait for the next bar anyway.** Always tight, but the drop arrives 1.4 s late.
> - **Launch on the next beat or half-bar.** A shorter wait, but the phrase sits off the bar.
> - **Launch on time and bypass the slow devices.** The drop lands, but the sound changes.
> - **Budget for it.** A Performance mode keeps long-latency devices out from the start.
>
> Say which, whether it's set per scene or per project, and what must never happen.

### 4. Never lose the music
- Recording goes to disk as it happens and survives a crash.
- [Removing a track or device](proposals/recording.md#removing-a-track-or-device) must leave a way back to the full take, including its automation.
- Never overwrite a project we can't read or that a newer version wrote.
- A missing plugin or sample keeps its saved state, and the song still plays from a freeze where one exists.

**Playing through a track.** A player can hear an input through a track while its clips play, or practise while the song rests. This is a choice on this computer. The take keeps what came in, before the devices, where it was played. The track stays in time with the mix. Other tracks can use long lookahead without making the player wait, unless they hear that track. See [monitoring](proposals/monitoring.md).

### 5. Nothing interrupts the audio
The interface, disk, network, plugin editors and agents can all stall without the audio noticing. An edit that would overload the engine doesn't take effect, and the app says why. A device that needs more latency than we can compensate goes in bypassed, with the choice to freeze, raise the budget or remove it. Third-party plugin code is the hard case; [SECURITY.md](SECURITY.md) covers how we contain it.

**Choosing a buffer.** The musician chooses how much time to give the audio thread. Change it at rest, once the take is safe. Keep the request on this computer. Show what the output actually asked for, how often we used up its time and how many gaps it reported. Never resize in the middle of a performance. The audio output and its two channels are chosen in the same place, under the same rules.

### 6. Say what's true
- Latency, limits, deferred launches and late notes are visible. A route runs uncompensated only when the musician chose that, for example for low-latency monitoring, and it stays marked. Silent fallback is a bug whenever it changes what someone thinks they are hearing.
- Every claim states its evidence: **proven**, **bounded-checked**, **tested**, **measured** or **unknown**. Third-party plugins and physical hardware can be measured, never proven.
- Make no claim to beat another DAW without a published test that others can repeat on the same fixture.

### 7. Export what was intended
Playback, freeze, stems and export use the same graph and the same scheduler. Say whether stems are additive or rendered through the master, because only one of those sums back to the mix.

### 8. A song opens anywhere, years later
The native format holds everything. Interchange formats such as DAWproject report what they drop. Opening and saving a project on a machine that lacks a plugin never destroys that plugin's state.

### 9. Desktop first, portable core
macOS, Windows and Linux are in the [CI workflow](../.github/workflows/ci.yml) from the first commit. They ran for the first time on 25 December 2026, when the repository got a remote. Check the result for each platform before claiming support. The engine also compiles to WebAssembly from the first commit, so a desktop dependency can't creep into it. A browser version is worth having later and never holds up the desktop.

Leave unsupported operations out by `cfg` with a reason and tell the
player what is available. The [browser can still name a format the
system cannot load](reviews/2026-12-29.md#what-the-next-work-needs).
These are the current limits.

| | macOS | Linux | Windows |
|---|---|---|---|
| CLAP plugins | Yes | Tested with our own test plugin only | No: plugin processes need a line and shared memory that we only have for Unix |
| VST3 plugins | Yes | No: nothing opens their files yet | No: the same as CLAP |
| Plugin windows | Yes | No | No |
| Realtime threads | Yes | No | No |

### 10. Local, private, no account
Everything works offline. There is no telemetry. Unreleased music never leaves the machine unless the musician sends it.

### 11. One set of commands
The interface, the command line and any agent submit the same commands, pass the same validation and share the same undo history. None of them gets a private way in.

### 12. Reuse on evidence, own the contract
Before writing a component, run the existing candidates against our fixtures and record what passed. Whatever we adopt, we keep our own time model, musical edits and acceptance tests. Keep the timing kernel small enough to review on paper.

### 13. Encode invariants once they settle
This document governs judgment. When a rule can be enforced by a type, a single owner, a lint or a test, move it there so nobody has to remember it.

## Non-goals

- **Not a clone.** Live and Bitwig are workflow references, not a specification.
- **No cloud.** No accounts, sync, hosted projects or live collaboration.
- **No in-app AI assistant for now.** Agents build this product and can drive it from outside through the same commands as everyone else.
- **No distributed live audio.** Remote rendering may come later. Live processing stays on one machine.
- **No plugin store or bundled sound library.**
- **No hosting of native plugins in a plain browser tab.** It can't be done, so don't design as if it can.

## Source license

Living Signal is published as source under the [MIT license](../LICENSE). Preserve third-party licenses and notices. Source publication does not authorize a binary release.

## Open decisions

Don't settle these in passing. Until each is decided, work to the assumption beside it.

| Decision | Assume for now |
|---|---|
| Binary distribution | No packaged releases yet. Link no copyleft dependency. |
| Late launches on stage | The whole scene waits for the next grid point that can work, as in the studio. |
| Plugin isolation in releases | A separate process by default, with in-process as an option. Measured and proposed in [decision 0002](decisions/0002-plugin-isolation.md). |
| UI framework | Rune is the candidate. Nothing outside the desktop package may depend on it. |
| Performance targets and latency cap | Measure on named hardware, then set them. |
| Product name | "Living Signal" stays out of file formats and plugin identifiers. |
