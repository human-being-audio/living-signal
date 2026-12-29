# What a musician should be able to do

Use Ableton Live and Bitwig Studio as the bar for editing MIDI and audio.
Judge parity by finishing real musical tasks. Keep a small song and the steps
for each task. Record what still takes a workaround, loses detail or needs
the mouse. Use [Product](PRODUCT.md) to break ties and leave its open decisions
open. These are goals. See the [current build](../README.md) for what works.

## Make a record, from the first note to stems

1. **Play through a finished mix.** Choose the smallest reliable audio buffer
   for this computer. See how long the input takes to reach the speakers,
   what the devices add and when the computer runs out of time. Record dry
   while playing through effects. Repeat with a slow device on another track.
   The player should hear no extra delay from it.
2. **Edit MIDI and audio with equal freedom.** Select across tracks, zoom to
   the pointer, snap or work freely, cut, duplicate, [crop](proposals/editing.md#crop-to-selection), slip, loop and move a
   phrase between the Launcher and Arrangement. Keep fades, notes and
   [automation with the phrase](proposals/editing.md#automation-follows-clips). Undo each gesture in one step. For MIDI,
   edit chords across clips, [velocity, release, tuning and chance](proposals/piano-roll.md#change-how-the-notes-play),
   [groove](proposals/groove.md) and per-note expression. For audio, [trim to a transient](proposals/transients.md), [reverse, fade](proposals/sound-edits.md), [set gain](proposals/gain.md), [change speed](proposals/varispeed.md), [crossfade](proposals/crossfades.md), warp,
   stretch and change pitch independently. Check sample placement and
   musical placement through a tempo change. Start with the [mixed phrase](proposals/editing.md).
3. **Build a sound once and play it anywhere.** Nest instrument, note and
   effect racks. Split chains by key, velocity or a selector. Map several
   parameters to one macro with individual ranges and polarity. Save a rack,
   recall it in a new song and compare the parallel paths at the output.
4. **Automate the whole performance.** Touch a control in a plugin editor,
   write it from hardware, then refine the same gesture as a curve. Cover
   stepped controls, macros, touch, latch, write, override and return to
   playback. Check the value at the device on seek, loop, latency change,
   reload and export. Keep mappings intact if a plugin is missing.
   Track CLAP and VST3 compatibility on macOS, Windows and Linux. Check
   discovery, editor focus and scaling, presets, sidechains, state recall,
   automation and recovery after a crash with named plugin versions.
5. **Comp a complete take.** Record successive passes into lanes, audition
   by phrase and swipe the best parts into a comp. Adjust joins, fades and
   timing while listening. Edit linked microphones together so phase holds.
   Keep every source take recoverable through undo, save and reopen.
6. **Finish what was played.** Run the [174 BPM performance](PRODUCT.md#the-test-we-design-against)
   with racks, automation and a comp. Capture it, reopen it on another
   computer, render stems and account for every difference from playback.
   Repeat with a plugin failure and an interrupted save.

## Make every interaction feel immediate

- Give the sound the most space. Keep waveforms, meters, notes, modulation
  and the playhead legible together. Use color consistently and give every
  signal a second cue. Inspect light, dark and high contrast at small and
  large sizes. Test keyboard and screen reader paths with the same commands.
- Scrub, drag, scroll and zoom a [dense 64-track song](decisions/0009-arrangement-drawing.md) during playback. Measure
  input to paint, frame times including the slowest frames, audio deadlines
  and memory growth. Report hardware, display rate, project, buffer and run
  length. Investigate stalls even when the average looks good.
- Use idiomatic Rust, small typed commands and one source of truth for each
  edit. Prepare work away from audio. Keep the headless core independent of
  the window. Profile the real path before choosing a new dependency or a
  faster implementation. Check recovery and compatibility as part of every
  change that writes music.

## Order of work

**Adopted on 26 December 2026.** Settle what songs and plugins will depend on
before adding the features that would freeze it. Each step ends with music.

The specified [20-minute performance](proposals/takes.md) now fits at
16 and 64 tracks and the [hosted checks](reviews/2026-12-29.md#an-entire-performance)
have run on all three systems. The warning covers the model budget.
[Repeated extra fields](reviews/2026-12-29.md#where-the-take-warning-stops)
can still exhaust Capture first. Protect the song at those limits and
make a blocking audio callback fail a test before expanding the instrument.

1. **Safe and settled.** [Keep every take](proposals/takes.md) until the player
   discards it, and mark where a recording lost frames. Agree the shared
   contracts below and move the song format to them. Add a
   metronome, a new song and a choice of audio device. *Done when* fault tests
   lose no take and CI passes on all three systems.
2. **A break at 174.** [Reading long sounds from disk](proposals/long-sounds.md)
   and [beat anchors](proposals/beat-map.md) are built. The
   [first pages of a launch](timing.md#the-first-frame-of-a-launch) are
   prepared even inside a long recording. [Slice sound](proposals/slicing.md)
   makes editable pieces and playable pads. [Keep pitch](proposals/stretch.md)
   separates tuning from tempo. [Find sounds](proposals/finding.md)
   auditions a file and adds it at Start. [Bounce in place](proposals/bounce.md)
   records clips with their instrument and keeps the mix editable.
   *Done when* three real breaks sit in time and sound good to the player.
   Listening is still open.
3. **Sound design.** Our eight devices have [controls](proposals/controls.md).
   [Mixer automation](proposals/mixer.md) reaches the sends too.
   [Touch, Latch and Write](timing.md#when-the-hand-lifts) work on faders
   in the window and on [reported editor gestures](timing.md#turning-a-knob-in-a-plugin).
   [Connections](proposals/ports.md) routes sidechains to plugins and
   additional outputs to tracks. Tested with the test plugins on macOS.
   [Racks](proposals/racks.md) and [macros](proposals/racks.md#macros)
   can be built in the window and play in both engines. [Save a
   rack](proposals/racks.md#save-a-rack) and load independent copies.
   [Sampler](proposals/sampler.md) plays a selection from memory or
   disk on the keys in both engines. A rack carries the selected frames.
   Choose a file or a cut with *On keys*, edit either end in the
   window and audition the selection at root. *Done when* the
   [layered bass](proposals/sampler.md#build-the-layered-bass) is
   built without another DAW. Tested through the window in rehearsal.
   Listening is still open.
4. **Performance and takes.** [Take lanes and comping](proposals/comping.md)
   keep the other audio passes on Capture. Pick, move, slip, fade and
   compare phrases on linked microphones. [Note chance](timing.md#note-chance)
   works in both engines. Capture keeps the hits and the silences when
   somebody performs or records. Next come per-note expression and
   settings for how a clip launches. *Done when* a comped vocal and a
   captured jam end up in one song. Tested in rehearsal through save,
   reopen and stems. Recording and listening by hand are still open.
5. **Alpha.** Named plugins, long sessions, engine scaling, signing and
   binary distribution. The [source license](PRODUCT.md#source-license)
   is MIT. *Done when* other producers finish tracks with it.

### Contracts to settle in the first step

[Decided together](proposals/contracts.md) on 26 December 2026, because racks,
macros, automation, sidechains and expression all store references to them.
Build only what the next step uses.

- **Parameters.** One address made of a device's id and a parameter's id.
  Keep the base value apart from automation and modulation.
- **Ports.** Name and type them. Allow several audio buses and more kinds of
  event than a note and a setting.
- **Notes.** Give each one a number in its clip that survives moving and
  transposing. Chance rolls by a lasting seed on each placed clip.
- **Sounds.** One description of how a sound is read: its source and range,
  its map from beats to frames, the algorithm and version, pitch and gain.
  Playing from memory or disk stays behind it.

Until the alpha, the song format can change without a migration, because nobody
else has a song. From the alpha on, every saved song keeps opening.

### Later

Plugin hosting on Windows and Linux, a browser version, ARA, stem separation,
plugins inside our process, a scripting interface and full MPE editing. Leave
room for MPE events in the contract now.

### With every step

Make a piece of music and count how often it needed another DAW. For the
[174 BPM performance](PRODUCT.md#the-test-we-design-against) that count should
reach zero. Check the parts that need real hardware, plugins and ears by hand.
Finish each slice from the song command through the window, accessibility,
persistence and export where applicable. Record what was tested, measured,
bounded-checked or proven, and what remains unknown.
