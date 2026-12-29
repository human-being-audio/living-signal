<!--
The screenshots are drawn by the program itself, without opening a window. To draw one again:

  cargo run -p desktop --example stills -- --still crowd --theme dark --settle --snap docs/images/launcher-dark.png --size 1280x720

launcher: crowd 1280x720 · late: late 1180x460 · chain: signal 1400x620 · arrangement: lanes 1180x340
Each comes with `--theme light` and `--theme dark`.
-->

<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
  <img src="docs/images/logo-light.svg" width="128" height="128" alt="">
</picture>

<h1>Living Signal</h1>

**A desktop DAW for electronic music, where timing stays right inside the device chain.**

Jam with clips, capture what you played, edit it, and export exactly that.

[Why](#why) · [What it does](#what-it-does) · [Try it](#try-it) · [Releases](#releases) · [Help wanted](#help-wanted) · [Docs](#docs)

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/launcher-dark.png">
  <img src="docs/images/launcher-light.png" alt="The Launcher with a 64-track project playing. Each track has a color, with the last bar of its sound under its name and a meter at the bottom. Clips that play are filled and show their progress. Clips that are queued are outlined and show the bar they will land on.">
</picture>

> [!NOTE]
> **Early, and moving fast.** You can play, record, capture, edit, mix, save and export today, on macOS, from source. The [source is available under the MIT license](LICENSE). There is no packaged release yet. [What's missing](#not-there-yet) is listed below.

## Why

Many good devices need to look ahead, and that makes the sound behind them late. Lining up the tracks at the end is not enough. A gate, a synced filter or a lane in the middle of the chain needs the right beat too.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/timing-dark.svg">
  <img src="docs/images/timing-light.svg" alt="A sound reaches a gate 128 milliseconds late. A gate that follows the playhead opens too early and cuts each hit short. A gate that follows the sound it receives lets each hit through whole.">
</picture>

In Living Signal, every device gets the musical time of the sound that is reaching it, exact to the audio frame. That covers notes, automation, sidechains, tempo changes and loops. A [contract](docs/timing.md) says precisely what is covered, and this is the test we design against:

> At 174 BPM, a bass runs through 128 ms of lookahead into a beat-synced gate, ducked by a kick on another track. Launch a scene on the next bar, switch oversampling on, record the jam into the Arrangement, then export stems. The notes, sidechain, gate, automation and recorded edits still describe the same performance.

## What it does

**It tells you the truth about latency.** Below, `Break` was pressed too late for bar 4. Nothing half-launches: the whole scene waits for bar 5, and the transport names the device that caused it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/late-dark.png">
  <img src="docs/images/late-light.png" alt="A scene queued for bar 5. The transport reads: 5, Spectral 85 ms.">
</picture>

**You can play through a track.** Choose an input and turn on [`Monitor`](docs/proposals/monitoring.md). The transport shows the estimated delay through the sound card and devices. Recording stays dry. A slow device on a separate track adds nothing to the wait. Tested with simulated inputs.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/monitor-dark.png">
  <img src="docs/images/monitor-light.png" alt="Monitor is on for the Bass input. The simulated round trip takes 140 ms, much of it in Spectral on that track.">
</picture>

**It turns a jam into a song.** Press `Capture` after playing something good. It becomes an ordinary Arrangement, knob moves and all, in one undo step. From there, draw lanes for the tempo and for anything that a plugin lets a song turn. Earlier runs [wait in a list](docs/proposals/takes.md#the-list-in-the-window) under `Capture` until you capture or discard them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/arrangement-dark.png">
  <img src="docs/images/arrangement-light.png" alt="The Arrangement, with clips on two tracks in their colors, the last bar of sound beside each, and lanes for the cutoff, resonance and voices of a plugin.">
</picture>

**Choose a phrase from another pass.** After recording a loop, press **Capture**. Select the recording and press ⌘K for **[Take lanes](docs/proposals/comping.md)**. Drag across the phrase you want on a pass. Or choose the pass with Up and Down, set the start with Left and Right and hold Shift to set the end. H plays that pass, J plays the comp and P picks the phrase. Link microphones from the same recording before choosing. One Undo restores the phrase on all of them.

**Edit MIDI and audio together.** Draw a box across tracks in the Arrangement. Press the ruler and choose **Clips** to split, trim, slip or loop the selection. Each gesture is one undo step. [Grid](docs/proposals/editing.md) sets the same division for notes and clips, including triplets. Hold Alt to drag freely. Pinch or use Ctrl and the wheel to zoom around the pointer. Shift-drag over the note editor to select a chord. A chain counts the places that share a clip. Choose **Clips → Make independent** to change [one copy](docs/proposals/editing.md#editing-just-one-copy).

**Take a filter sweep with a phrase.** Select the clips and turn on **Clips → [Automation follows clips](docs/proposals/editing.md#automation-follows-clips)**. Brackets mark the part of each lane that will move. Duplicate, cut or paste the whole phrase on the same tracks. Undo restores clips and automation together. This starts off each time you open a song.

**Find a sound.** Press ⌘F for **[Find sounds](docs/proposals/finding.md)**. Choose a folder and type part of a WAV file or folder name. Return moves to the first match. Return on a file auditions it. Choose a start on the waveform. **Add to new track** puts the whole file at Start. The audition stays out of Capture and export.

**Play a sample.** In Find sounds or Edit sound choose **[On keys](docs/proposals/sampler.md)**. Drag the ends of the selection or type the first frame and the first frame to leave out. **Audition sample** plays just the selection. **Apply** puts it on a new track. In **Controls**, set **Root key** by name or number. **Gate** releases the sound when you lift the key. Switch to **One shot** to let a hit finish.

**Bounce in place.** Select clips on the Arrangement and press ⌘Shift+B for **Clips → [Bounce in place](docs/proposals/bounce.md)**. Each track gets one recording with its instrument. Effects, sends, mix and track timing stay editable. Press the progress button to stop. One Undo brings back the original clips.

**Reverse or fade a sound.** Choose **Clips → Edit sound** or press **Edit sound** above the notes. Pull the handles on the [waveform](docs/proposals/sound-edits.md) or type the fade lengths in milliseconds or frames. Apply changes the selected cuts together. Command-R reverses them in one step. The WAV stays untouched.

**Balance individual cuts.** In **Edit sound**, set [Gain](docs/proposals/gain.md) before the track effects. Type a value like −4.5 dB or pull the slider. Double-click to reset. Turn off **All cuts** to change just one. At −60 dB only the sound goes silent. Notes over it keep playing.

**Change speed and pitch together.** In **Edit sound**, choose half speed for an octave down or double speed for an octave up. Type a percent or [an exact ratio](docs/proposals/varispeed.md) like 3/2. The cut still starts on the same beat. Slowing it can leave the end outside the clip. Speeding it up can leave silence. Undo restores speed, gain, direction and fades together.

**Put a hit on a beat.** Select a sound and choose **Clips → [Beat anchors](docs/proposals/beat-map.md)** or press ⌘B. Double-click the hit in the recording or press A, then type its beat in quarter notes from zero. Use the arrow keys to move by a frame. Apply once to change all the cuts that share these anchors. Choose **Make independent** first for one exception. The recording follows tempo changes.

**Keep the pitch of a break.** In Beat anchors choose **[Keep pitch](docs/proposals/stretch.md)** or press P on the waveform. Leave Tune at zero or enter cents up or down. A semitone is 100 cents. For microphones recorded together, choose **Link selected** only if file frame zero is the same moment in each recording. They will share both the anchors and the tuning. Apply changes them in one step.

**Crossfade two takes.** Select adjacent clips on one Arrangement track. Choose **Clips → [Crossfade](docs/proposals/crossfades.md)** or press Command-Shift-F. The first recording needs unused audio past the cut. Drag Length or type ms or frames. Apply keeps both clips selectable and leaves other uses alone. Select the same pair to adjust or remove the join.

**Keep just the part that plays.** Choose **Clips → [Crop to selection](docs/proposals/editing.md#crop-to-selection)**. Each selected phrase gets its own cycle. The original clips and WAV files stay intact. Select all joined pieces of a split phrase together.

**Cut on a hit.** Select the tracks’ clips and choose **Clips → [Find transients](docs/proposals/transients.md)**. Pick a hit, zoom in and adjust it one frame at a time. Split or trim every selected clip crossing that point, including MIDI. To leave room for the short fade at a new start, choose **64-frame lead-in**.

**Make an instrument from a phrase.** Select one or more clips in the Arrangement and press ⌘Shift+T for **Clips → [Slice sound](docs/proposals/slicing.md)**. Choose Transients, Anchors or a grid. Adjust the lines, then press Return. The pieces stay in place and you can play them on `1234`, `QWER`, `ASDF` and `ZXCV`. Use **Map** to play from a controller. Stop and **Capture** to keep a performance. Press ⌘Shift+P to bring the pads back.

**Edit a chord across instruments.** Select clips on different tracks and press Return. The [shared piano roll](docs/proposals/piano-roll.md) shows each source once. Shift-click or draw a box with Shift, then move, stretch, duplicate or change velocity in one step. The filled notes belong to the active clip. Its name opens a list of all the sources.

**Tune a note or a chord.** Choose **Tuning** above the notes. Pull a pin or type cents and press Return. Try `-12.5` with Bass. **Release** sets how fast you let go for instruments that respond to it. [Both controls](docs/proposals/piano-roll.md#change-how-the-notes-play) work across clips. Shift makes a drag ten times finer.

**Move notes between clips.** Copy or cut notes, press the ruler above the notes and paste. Open **Notes** at its left for **Quantize settings**. Preview how far to move each attack and dial in swing, including exact two-to-one swing. Apply edits the selected notes together. Command-U repeats the settings with the current grid. Use Ctrl on Windows and Linux.

**Borrow the feel of a bar.** Select drum notes and choose **Notes** then **Copy groove**. Select a bass phrase and press **Groove**. [Read the accents](docs/proposals/groove.md#read-a-groove) against the grid. Adjust timing and velocity separately. **Apply** changes the selected notes across clips in one undo step.

**Move a phrase between views.** In the Launcher, press **Edit** and use an arrow to place one clip or a scene at the start mark. In the Arrangement, choose **Clips** and **New scene from clips** to take a phrase into the Launcher. Copy, cut and paste work across tracks. [See which copies stay linked.](docs/proposals/editing.md#between-the-launcher-and-arrangement)

**It shows what every device costs, and what it does to the sound.** This is the chain from the test above, with the last bar of sound behind each device. On the right is the spectrum of the track, in front of the mix. Equalizer and Spectral are stand-ins that only add latency.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/chain-dark.png">
  <img src="docs/images/chain-light.png" alt="The bass track's devices: Bass, Drive 0.7 ms, Equalizer 43 ms, Spectral 85 ms, Gate, and a Ducker that listens to the drums. Each shows its sound and how loud it gets. The gate cuts the sound into steps, and the ducker makes room for each kick.">
</picture>

And the rest:

- **Plugins can't take the song down.** Each CLAP or VST3 plugin runs in a process of its own. If one crashes, you lose its sound, not the song.
- **Edit while it plays.** Add tracks, move devices and change the tempo without stopping. Keys sound whether or not the song is running.
- **Recover your work.** The app keeps unsaved edits and takes in the background. If [Capture fails](docs/proposals/recording.md#when-capture-cannot-write-the-take), the last complete recovery copy keeps its recordings. A damaged song says what was left out.
- **It's yours.** It works offline, with no account and no telemetry.

### How we know

We say how each result was established, and what we don't know.

| Claim | Evidence |
|---|---|
| Devices get the time of the sound that reaches them | The core rules are **proven** with a solver for two paths. **Tested** on 2,000 random graphs, and against two references that share no code with the engine. |
| The example jam replays to the same samples after Capture | **Tested** with our own devices. [Limits on looped performances](docs/reviews/2026-12-26d.md) |
| Playback and export agree for the design jam | **Tested** [bit for bit for 32 beats](docs/reviews/2026-12-29.md#an-entire-performance) with our devices. The separate [stem sum test](crates/headless/tests/routing.rs) accepts either sign of zero. |
| A crashing plugin costs only its own sound | **Tested** on macOS |
| Live playback keeps up | **Measured** for 30 seconds on one Mac mini: 5,683 buffers, none missed |
| Edits to a large song are heard quickly | **Measured** on an M2 Pro: deleting one of 200 tracks takes 60 to 70 ms |
| [Long recordings](docs/proposals/long-sounds.md) need little memory | **Measured** on an M4 Max: 16 tracks, each playing another place in a file of 20 minutes, took 287 MB with nothing missed |
| The frozen songs match their saved sound | **Tested** on [macOS, Windows, Linux and WebAssembly](docs/reviews/2026-12-29.md#an-entire-performance) for the linked revision. Other machines and songs remain open. |

The details, and what is still open, are in the [obligations](docs/timing.md#obligations).

### Not there yet

- Modulation.
- Plugin processes on Windows. On Linux only our own CLAP test plugin has been checked. VST3 loading and plugin windows require macOS.
- A large set of devices. The first eight are Kick, Bass, Sampler, Drive, Gate, Echo, Ducker and Soft clipper.

Some things we [don't plan to do](docs/PRODUCT.md#non-goals), such as cloud accounts, a plugin store or an AI assistant in the app.

## Try it

You need [Rust](https://rustup.rs) and, for the short commands, [just](https://just.systems). The right version of Rust installs itself. The first build takes a few minutes.

```sh
git clone https://github.com/human-being-audio/living-signal.git
cd living-signal
just app
```

A small jam opens at 174 BPM. Turn your speakers down a little, then:

1. Press `Drop`, and the song starts with it.
2. Press `Second drop`. It comes in on the bar that is shown beside it. Switch on `Oversampling` under the bass.
3. Press `Capture`, then open `Arrangement`. What you just did is there.
4. Drop a WAV file on it, add one of your plugins, or press `Map` and touch a pad on your MIDI controller.
5. Use headphones. Press `Edit`, then the microphone of a track, and choose an input. Open the same menu and turn on `Monitor` to hear yourself through the track's devices. Try it while stopped, or play over a clip. Press `Capture` to keep what came in while the song played.
6. Stop and open `Monitor` or `Latency` in the transport to [choose a buffer](docs/proposals/monitoring.md#choosing-a-buffer). Try 64 frames for live playing. Go up a step if you see missed deadlines or dropouts. The default is 256. The device can choose a different size. On macOS this setting can affect other apps on the same device. `Audio output` below it chooses [where you hear the song](docs/proposals/monitoring.md#choosing-an-audio-output), and on which two channels of an interface.

| | macOS | Windows | Linux |
|---|---|---|---|
| The program | Developed and played here | Not tried by hand yet | Not tried by hand yet. Needs `libasound2-dev` to build. |
| CLAP and VST3 plugins | Yes | Not yet | Not yet |

CI runs on all three. The [latest runs](https://github.com/human-being-audio/living-signal/actions/workflows/ci.yml) say how each is doing.

For development, see the [Rust checks](docs/decisions/0005-rust-checks.md) and [Python checks](docs/decisions/0006-python-checks.md).

## Releases

**There are none yet**, so there is nothing to download. When there is one, it will be on the [releases page](https://github.com/human-being-audio/living-signal/releases). To hear about it, choose **Watch → Custom → Releases** at the top of this page.

Until then the song format can still change, and a newer version may not open a song you made with an older one. From the first release on, every version of the format stays readable.

## Help wanted

You don't have to write code to help. This is what would help most:

| If you… | We'd love |
|---|---|
| **perform live** | Your answer to an open question: when you hit a scene too late, should it wait for the next bar, land on the next beat, or bypass the slow devices? [The options](docs/PRODUCT.md#late-launches-on-stage) |
| **own a lot of plugins** | A report of how they do. [One command](#report-on-your-plugins) tries them all, silently. |
| **use a screen reader** | An hour with the window. Every control has a role and a name, but nobody has tried it for real. |
| **run Windows or Linux** | To know if it builds, opens and plays. Later, help with running plugins there. |
| **like breaking things** | A song, a launch or a chain where something lands on the wrong frame. The smaller, the better: it becomes a test. |

[Open an issue](https://github.com/human-being-audio/living-signal/issues/new) for any of these.

**Before you write code**, please open an issue describing what a player should be able to do and how to check it.

- Read [the product principles](docs/PRODUCT.md) and the doc for the part you're changing.
- Bring evidence. Say if something is proven, tested, measured or unknown.
- Never loosen a timing test to make it pass.
- Run `just check` before each commit.

The same rules hold for people and for coding agents. [AGENTS.md](AGENTS.md) has all of them, and every command.

<details>
<summary><b>What <code>just check</code> needs</b></summary>

<br>

[uv](https://docs.astral.sh/uv/), [cargo-nextest](https://nexte.st), [cargo-deny](https://embarkstudios.github.io/cargo-deny/), [zizmor](https://docs.zizmor.sh), Python 3.11 or newer and Node. Set up the pinned solver, Ruff and ty once.

```sh
just setup-python
just python
```

</details>

<a name="report-on-your-plugins"></a>
<details>
<summary><b>Report on your plugins</b></summary>

<br>

On macOS, this loads each plugin in a process of its own and says how it went. Nothing is played aloud, and the report stays on your computer.

```sh
cargo build --release -p plugin-worker && cargo run --release -p rack --example installed
```

The report names the plugins you own, so read it before you share it.

</details>

## Docs

| | |
|---|---|
| [Project goals](docs/GOALS.md) | Musical tasks for editing parity, racks, automation, comping and performance |
| [Product](docs/PRODUCT.md) | What this is, what wins when goals collide, and what is still undecided |
| [Timing](docs/timing.md) | The contract, what is proven, and what is open |
| [Architecture](docs/ARCHITECTURE.md) | Early decisions that hurt other DAWs, and what we do instead |
| [Design](docs/DESIGN.md) | How the window looks, behaves and speaks |
| [Security](docs/SECURITY.md) | What we protect, what we trust, and what we leave alone |

## License

Living Signal is available under the [MIT license](LICENSE). Copyright © 2026 Human Being Audio and contributors. Vendored code keeps [its own license and notices](vendor/README.md).

The public history begins with a source snapshot. Earlier commit IDs in research notes, reviews and decisions refer to the original development history.

"Living Signal" is a working name.
