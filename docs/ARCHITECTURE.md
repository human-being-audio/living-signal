# Architecture Principles

Every DAW is shaped by a few early decisions that nobody could change later. This file names the ones that hurt others most, says what we do instead, and says how far that is true today. Read it before adding a type that a song, a plugin or another thread will depend on.

The [26 December 2026 review](reviews/2026-12-26.md) and its follow-ups on [sounds](reviews/2026-12-26b.md), [phrases](reviews/2026-12-26c.md), [boundaries](reviews/2026-12-26d.md), [shared beats](reviews/2026-12-26e.md), [held notes](reviews/2026-12-26f.md), [what was played](reviews/2026-12-26g.md) and [the beats of a recording](reviews/2026-12-26h.md), [the review before stretch](reviews/2026-12-27.md), [the review before adding more controls](reviews/2026-12-27b.md), [the review before touch](reviews/2026-12-27c.md), [before connecting plugins](reviews/2026-12-27d.md), [before racks](reviews/2026-12-27e.md), [before the sampler](reviews/2026-12-27f.md), [before take lanes](reviews/2026-12-27g.md), [before note chance](reviews/2026-12-27h.md) and [after note chance](reviews/2026-12-27i.md) trace the claims below to tests, measurements and open questions. The timing contract sets the rules. A measurement on one computer cannot promise a deadline on another.

## The rule

> What a song file, a plugin or a script can see is for ever. Everything else is ours to change on any day. So decide the first kind as if it could never be fixed, and keep the second kind out of it.

For ever begins with the first release that somebody else gets, the [alpha](GOALS.md#order-of-work). Until then nobody else has a song, so a change of the format needs no converter, and nothing is built for older files. The owner decided this on 26 December 2026: "we're entirely greenfield so you dont have to worry about old formats".

A shortcut inside the program costs a refactoring. A shortcut in a file costs everyone's songs. When a decision is of the first kind and we can't make it properly yet, refuse the case instead of approximating it.

## What bites later, and what we do

*Tested* means that a test would fail if it stopped being true. *Measured* means that somebody has looked at the numbers, and nothing fails if they get worse. *Open* means what it says. The [latest review](reviews/2026-12-29.md#evidence-for-the-architecture-table) names a test for each row, and says for which parts there is none.

| | Concern | What we do | State |
|---|---|---|---|
| 1 | **Time.** Rounding to ticks or floating point drifts, and changing it later touches every stored position. | Positions are exact fractions of a beat. Sound counts whole frames. One rounding rule connects them. | Tested through tempo changes, ramps, time signatures and loops. [Turning a loop into an Arrangement](reviews/2026-12-26d.md) keeps the tested file frames at the original playback rate. [Each pass keeps its own tempo](timing.md#tempo-across-repeated-passes). Length edits [keep exact offsets or leave the clip alone](proposals/editing.md#changing-a-source-length). Large denominators can still exceed the arithmetic budget. [How exact it is](proposals/tempo-map.md). |
| 2 | **Compensation.** Added late, it covers the sound and forgets automation, modulation, sidechains or the beat a device sees. | Compensation *is* the graph. Every device gets the musical time of the audio that reaches it. | The checked plan and the delay display both follow sidechains from the device that listens. Tested with a simulated pulse. A [key naming an unsupported port](reviews/2026-12-27d.md) stays silent. See the [review](reviews/2026-12-26.md). |
| 3 | **Identity.** Parts found by position break when something is moved, merged or repaired. | Give every part that can be addressed elsewhere a lasting id. Preserve the identity of the others through an edit. | Clips, placements, tracks, devices and controls keep ids. [The fields of a Launcher action](../crates/project/tests/slot_actions.rs) move with it, even across tracks. Moving or deleting a selection checks each placement id even after an identical paste. [Replacing an implicit seed](../crates/project/tests/chance/identity.rs) can change the rhythm and make the song unsaved. What is turned is [found by id in the program too](#the-song-file), so a hand, a lane and a pad stay on it while other parts come and go. Deleting a part takes its lanes and pads along in the same step. Explicitly replacing a built-in also drops its bindings even if the replacement has the same id. Tested with [ids written by hand](../crates/project/tests/addresses.rs). A note and a cut have [a number in their clip](#the-song-file) that stays when they are changed. Lane and tempo points can share a beat. Keep their file order at a jump, including when the reader puts a shuffled lane into time order. [Capture keeps matching placements](reviews/2026-12-26b.md). Capture keeps points outside a hand turn, including repeated holds and both sides of a jump. A duplicate lane no longer becomes active after deletion of the first and a save. A knob for a missing lane stays unbound after adding one. |
| 4 | **Notes as 7-bit messages.** Velocity, tuning and per-note expression are squeezed in afterwards. | A note is a thing with a length, not two messages. Its velocity and its release have 16 bits, and its tuning is exact to 2^-25 of a semitone, as in MIDI 2.0. [Chance](timing.md#note-chance) uses a number for each note or group, the placed clip, its turn and previous visits to that place. Expression will belong to the note. | Tested the draws against a written rhythm through a ramp and a sidechain, both stems, three loop visits, live edits, recording, Capture and recovery. Tested through the controller, Capture and simulated plugin adapters. The MIDI 1 controller has seven velocity bits and no tuning. The plugin fallback to MIDI 1 loses tuning too. A second track can take a held key. Both engines reject an oversized plugin request. Live input [reserves room for releases](timing.md#playing-by-hand) before accepting an attack. The [number of a CLAP voice](decisions/0008-plugin-notes.md) belongs to one plugin instance. Renumbering preserves the draw even at the limit of the counter. Two channels playing the same pitch on one track share a sounding key. Per-note curves and their voice routing [remain open](reviews/2026-12-27i.md#what-other-hosts-teach-us). |
| 5 | **Parameters.** Known by number, stored as a share of a range that a later version changes, and so old automation lies. | Known by the plugin's own lasting id. Stored as a plain value where the format has one. A hand and a modulator never write into each other. | Tested at [jumps on a loop or hand turn](timing.md#controls), including Capture and reopen. A [release](timing.md#when-the-hand-lifts) reaches each engine during a change of devices. A simulated plugin received the same sequence in export. [Editor turns](timing.md#turning-a-knob-in-a-plugin) were tested through both adapters with the test plugin in a separate process. Tested with [a late first point](reviews/2026-12-26d.md) when only the plugin knows the initial setting. The file and messages to the plugin worker keep the tested plain values bit for bit. VST3 passes normalized values to the processor. Keep these in a song even when the editor can translate them into plain units. Entry on a stepped integer control [lands on whole values](../crates/studio/tests/lanes.rs). Of 256 plugins on one Mac, 250 say what their values mean, 48,000 settings in all, and half of them say all of it in 25 ms. The editor and both engines [resolve control names and numbers](../crates/headless/tests/remote/addresses.rs) by device. An unbound lane keeps its points and sends nothing. A VST3 instance reporting changed parameter numbers is stopped. Silent changes are undetectable. A CLAP clear is ignored. A [grouped VST3 edit](reviews/2026-12-29.md#two-knobs-in-a-plugin) can reach two different pieces. [Rack macros](#macros) move controls on our devices. More general modulation is open. [Tested](reviews/2026-12-27b.md) when a preset removes permission to automate a control, and on both sides of a stopped edit inside a ramp. |
| 6 | **Sound that changes with an update.** | Each of our devices has a version of its sound, saved in the song. An improved one is a new version beside the old. | The original sound is frozen. Both versions of Drive are [tested after rack recall](../crates/headless/src/drive/tests.rs) against an independent filter from the first input on either side. Zero and future versions are unavailable. [Tests](../crates/headless/tests/described.rs) check the declared role of all eight built-ins when a version is missing. Unknown settings cannot turn an effect into an instrument. |
| 7 | **Sound that depends on the computer.** The usual `sin` and `tanh` differ between systems, so one song has many exports. | All of our sound comes from the same arithmetic everywhere. A lint refuses the system's own. | A [device example](../crates/headless/tests/described.rs) checks 204,800 frames at 48 kHz with the default setup. It leaves out Sampler. At 44.1, 48 and 96 kHz the two engines and export have been checked against stored hashes for [a large song](../crates/headless/tests/frozen/main.rs), [mapped slices](../crates/headless/tests/frozen/slices.rs) and [Keep pitch](../crates/headless/tests/frozen/stretch.rs) on macOS, Windows, Linux and WebAssembly in [one public run](reviews/2026-12-29.md#an-entire-performance). Intel Mac and other songs remain open. |
| 8 | **Playback and export differ.** | One graph, one scheduler, one set of devices. Export is playback without a clock. | [Tested bit for bit](reviews/2026-12-29.md#an-entire-performance) for 32 beats with our devices at 174 BPM and all six buffer sizes. A [cut in a ramp](timing.md#keeping-part-of-a-line) keeps the earlier mute on its frame through Capture, reopening and export. A simulated plugin got the same ramp after Capture and reopen at the boundary in the [phrase review](reviews/2026-12-26c.md). [Tested across returns](reviews/2026-12-26d.md) including reversed files, held notes and changing tempo. A one-pass take starting part way through a sound fades in. [Edited releases](reviews/2026-12-26g.md#fixes-before-adding-more-editing) have been tested through Capture, a second device change and export. Live inputs and the hardware clamp stay out of export. A plugin can change its sound or delay offline. A [launch that loses its scene](reviews/2026-12-26e.md) keeps its file through edits and Capture. An [overdub on another pitch](../crates/headless/tests/touch/unison.rs) preserves notes that meet after a rate change. A [chord keeps its order](timing.md#several-keys-on-one-frame) through a plugin handover, Capture and reopening. [Audition](proposals/finding.md) stays out of the export. [Bounce](proposals/bounce.md) prints the source and instrument before the mixer and effects. |
| 9 | **Stereo everywhere.** Two channels baked into buffers, plugins and routing. | See [Channels](#channels). | Open. The type is still two channels. |
| 10 | **One core.** A chain can't be split, and one busy track stops the rest. | Run each plugin in its own process. Offer independent work before collecting results. Keep local processors on the audio thread. Share them with helpers only for offline rendering. | Measured on [one Mac](decisions/0002-plugin-isolation.md#many-plugins). At 64 frames, 64 plugins took a fifth of the buffer in that test. Three quarters of a buffer is the cutoff for offering plugins more time. See the [cost of keeping the live devices on one thread](decisions/0007-live-processors.md). The [graph comparison](decisions/0001-audio-graph.md#rechecked-on-27-december-2026) measures the live adapter as well as the library. No hard deadline has been established. |
| 11 | **Plugins inside the host.** One crash takes the song, and each change of processor or format breaks old ones. | Out of process, matched by format and id, with their state kept word for word if they are missing. | Tested with separate processes on macOS. [Refused requests](timing.md#when-a-plugin-cannot-take-a-block) can lose sound. Surviving strikes return in order. No bridge for Intel plugins. On Linux only the test CLAP plugin has been checked. VST3 loading and plugin editors require macOS. Windows has no worker transport. With the test plugin, CLAP devices without audio ports accept timed changes and VST3 main buses marked as control voltage are refused. An [unsupported version of a plugin device](../crates/studio/tests/on_disk/presets.rs) keeps its state without asking for a worker. A [channel left unwritten](../crates/plugin-worker/tests/plugin.rs) starts empty each piece. |
| 12 | **The interface does the engine's work,** so a slow window is a gap in the sound. | The audio thread only takes finished work, and never allocates, locks or waits on us. | Allocation counters cover the tested playback paths. [One wait limit](timing.md#one-request-from-the-sound-card) now covers all parts of a hardware request. The [job table](decisions/0007-live-processors.md) is now offline only. A [shared device](decisions/0004-audio-handover.md#one-device-in-two-engines) and its history each move by one atomic pointer. The callback never retries either exchange. A block plus 384 repairs touched no heap in the [tested path](../crates/engine/tests/engine/remote/recovery.rs). A [long sound](proposals/long-sounds.md) stays in its file. The audio thread marks the pages that it will need and never waits for one: a page that isn't there is silence, and [is counted](../crates/headless/tests/realtime/long.rs) without touching the heap. The [opening of a clip](timing.md#the-first-frame-of-a-launch) can visit several places in the file. These tests cannot detect a lock. Still to try with a real sound card. |
| 13 | **The engine is the transport,** so nothing sounds while the song is stopped. | They are two things. Keys always sound, tails ring out, and everything sleeps when nothing can be heard. A song still starts from new devices, so that a take replays. | Tested with keys, tails, [silent gaps in a sample](../crates/headless/tests/sampler/past.rs) and fresh playback. Monitoring deliberately keeps processing while stopped. |
| 14 | **Edits that need the music to stop.** | A live edit takes effect at a defined frame. Tracks, controls and devices are matched by their ids, so those that stay never notice the others. | Tested for tracks, devices, controls, multi-clip MIDI edits and the repeat period of mixed clips after growth. [Growing at the old turn](../crates/model/tests/touch/chance.rs) adds no extra attack in Capture. Tested through a tempo change on a later pass, export and reopen. A replacement instrument [keeps the scheduled notes](timing.md#which-keys-a-new-instrument-hears) across another edit. Its retracing is bounded. A new sampler needs the available warm-up even if its neighbours stay. A launch cannot go back into those notes. Earlier tempo changes and an echo that needs more room require a stop. Change the audio buffer between takes. [Deleting another track](../crates/headless/tests/routing.rs) keeps a muted group silent on replay. [Measured](#a-thousand-of-everything). |
| 15 | **Undo that copies the song,** or leaves the plugins out. | One gesture is one step. Share unchanged song data. Keep plugin state beside the history. | Tested for gestures, plugin recall and [an initial preset after Redo](../crates/studio/tests/common/plugin_state.rs). If Undo has no earlier song with every performed track, [Capture offers one](proposals/recording.md#removing-a-track-or-device). Clip, track and scene contents are shared. Handle lists, controls, tempos, meters, mappings and the master can still be copied. Export reads the plugin state without marking an edit as saved. |
| 16 | **Files that only the newest version opens.** | A file says which abilities it *needs*, and is refused by name for those alone. Whatever else we don't know is written back. From the first release on, every format stays readable, checked with real files of each. | Until then only the newest version opens, and any other is refused by a sentence and left alone. Tested. [Tested Launcher actions](../crates/project/tests/slot_actions.rs) through move, Undo and reopening. Tested other unknown fields, including the two sides of an edited jump, split placements and the notes and cuts of an overdub. After Capture a lane field follows the same control, beat, place on that beat and value. Tempo and meter fields stay with matching points. The reader [preserves large numbers](#the-song-file) and reserves one field name. The [field inventory](../crates/project/tests/songs/4-keys.txt) covers the fields used by the examples, including a [slice bank, binding and limited readings](../crates/project/tests/songs/4-slices.json). Saving preserves broken lists through [recovery and Save As](../crates/studio/tests/sounds/anchors.rs). A new controller mapping no longer inherits unknown fields from one it replaces. [Rack files](../crates/project/tests/preset.rs) reserve the nesting needed to save the song. [Refused selections](#sampler) stay silent even after making room for them. Resizing a [comp join](reviews/2026-12-27h.md#what-broke) preserves extra fields on the join and the outgoing reading. [A cropped chord](../crates/project/tests/frozen.rs) keeps both turn counts and nested extra fields. |
| 17 | **Losing takes.** | Keep unsaved changes within half a second when possible. Request a performance snapshot every four quarter notes of progress. Keep the previous copy usable until the next one succeeds. Keep every finished take until somebody captures or discards it. Warn if the performance cannot become a take. | The writer decodes the complete record in memory before replacing the previous copy. [Rehearsals](reviews/2026-12-26g.md#fixes-before-adding-more-editing) check what survives removal of a recorded track or control, Undo and reopening. The [newest compatible pending take](proposals/takes.md#what-is-built) without loop passes can stay in the record. The writer reuses separate files for the others and can update one when its passes arrive. Tested with copies of the folder taken between runs and during one, and by reading the record over and over while takes come and go. A take is played at the rate that it was heard at, so [the next output can have another](../crates/studio/tests/recording/outputs.rs). If the disk has lost the end of a tape, [the take and its clip say so](../crates/studio/tests/recording/lost.rs). Tested with deep fields, an invalid take, a failed write and refused expansion of extra fields. Switching inputs in a bar [keeps both recordings](reviews/2026-12-26d.md). [Overlapping edits after Stop](proposals/recording.md#edits-after-stop) stay in the private recovery record with an Undo step. A capture stays in the song by its recording ids. Before releasing a tape, [check the bytes](../crates/studio/src/studio/shelf/recordings.rs) too. A truncated pass list cannot release an earlier input. A [second sound with identical bytes](../crates/studio/tests/recording/undone.rs) cannot stand in for one. A [failed Stop](proposals/recording.md#when-capture-cannot-write-the-take) preserves the previous checkpoint. [Later song edits](proposals/takes.md#recovery-after-a-refusal) can survive separately. The [specified 20-minute launch](proposals/takes.md) fits at 16 and 64 tracks. There is a warning before the model fills. [Repeated extra fields](reviews/2026-12-29.md#where-the-take-warning-stops) can exhaust the project budget first. Gestures after the last checkpoint are still at risk. Changes are grouped for 300 ms. The half-second goal depends on scheduling and the disk. Sudden power loss remains untested. A pending take keeps its [originals after Undo](../crates/studio/tests/sounds/anchors.rs). A [saved copy](../crates/desktop/tests/window/comping.rs) includes unchosen passes. |
| 18 | **Routing as a special case.** Groups, returns and the master each work in their own way. | One kind of track. A group, a return and the master are tracks that hear others. | [Checked deletion](../crates/project/tests/routing.rs) at every position in all 125 four-track groupings without cycles. Only direct children inherit the deleted track’s destination. Tested sends, returns, sidechains and the master on selected routes. The master has its own identity and destination. [Checked 3,072 combinations](reviews/2026-12-27e.md) of group paths, sends and ducker keys against edits and both readers. A [custom binding](reviews/2026-12-27i.md#a-silent-custom-route) can pass the latency check with no path to the speakers. |
| 19 | **A mix that is never neutral.** | Sound that nobody changed comes out as it went in, bit for bit. A mix is the sum of its tracks. | Tested for unmodified audio and the sum at the master. The test of the sum treats the two signs of zero as equal. Individual routes can be checked bit for bit. A full unit of gain takes 5 ms within one frame at 44.1, 48 and 96 kHz. |
| 20 | **Access added at the end.** Screen readers, keyboard use, high resolution. | Every control has a role and a name of its own from its first day, and tests press them by it. | [Window tests](../crates/desktop/tests/window/names.rs) launch and stop by keyboard and accessibility action with repeated track and scene names. They check distinct controls in the 64-track Launcher, Arrangement labels with commas and focus after renaming. A reader asking for less velocity [keeps very soft notes quiet](reviews/2026-12-26g.md#fixes-before-adding-more-editing). [Tests](../crates/desktop/tests/window/names.rs) separate a title with “automated” in it and send names with “to” in them. [Connections](../crates/desktop/tests/window/ports.rs) distinguishes even two missing plugins with the same output. A [queued slot](../crates/studio/tests/studio/launching.rs) keeps its source. A late slot names the delay on its own track. A physical screen reader remains untested. |
| 21 | **Private ways in.** Scripts and controllers get another interface, which breaks. | Keep the same musical actions available from the window, controllers and future scripts. | A live controller can send a gesture straight to the show. A scene command and a pad reached the same beat on two tracks in the [review](reviews/2026-12-26c.md). A [further comparison](reviews/2026-12-26f.md#evidence-for-the-architecture-table) covered seven mapped actions at all six buffer sizes. The [studio timestamps receipt](timing.md#playing-by-hand). The host drops the driver timestamp. [Tested](../crates/studio/tests/studio/touching/faders.rs) pickup of a send and rapid turns on a playing lane while the window waits. Hardware travel time remains open. The external channel and its addresses remain open. A new physical knob has to pick up a fader again, including after Undo. |

## What depends on what

The renderer and the song model both depend on timing. Neither imports the other. Headless puts them together. Platform audio and MIDI belong in Host. The window depends on the studio. Only the window depends on Rune.

[The package check](../tools/boundaries.py) reads the direct dependencies that Cargo sees on all platforms. It distinguishes examples and tests from the shipping libraries. A new crate or a new kind of connection needs a place in that list. The [Rust checks](decisions/0005-rust-checks.md) describe what each gate can establish.

## Who paid for it

Sources checked on 25 and 26 December 2026. Where a vendor didn't say that an early decision was the cause, that is our reading.

- **Time.** Ardour 7 rebuilt itself on two exact time domains after years of [conversion bugs](https://ardour.org/news/7.0.html), and 7.1 still fixed [serious ones](https://ardour.org/news/7.1.html), in tempo ramps too.
- **Compensation.** Reason still lists CV, MIDI, automation, feedback and returns as [not compensated](https://docs.reasonstudios.com/reason13/delay-compensation). Tracktion [replaced its whole graph](https://forum.juce.com/t/tracktion-engine-update/42115), partly for this.
- **Identity.** [Live 12.1.11 and 12.4.15](https://www.ableton.com/en/release-notes/live-12/) both report fixes involving duplicate note IDs. Only the earlier entry here describes damaged sets.
- **Notes.** Cubase 16 keeps its old way to convert velocity so that songs from before MIDI 2.0 [don't change](https://forums.steinberg.net/t/questions-regarding-midi-2-0-support-in-cubase-16/1047449).
- **Parameters.** VST3 warns that a stored share of a range [can turn invalid](https://steinbergmedia.github.io/vst3_dev_portal/pages/Technical+Documentation/Parameters+Automation/Index.html) when a parameter's choices change. [CLAP](https://raw.githubusercontent.com/free-audio/clap/main/include/clap/ext/params.h) stores plain values, and modulation apart from them.
- **Sound.** Live 12.4 loads old songs with [Erosion Legacy](https://www.ableton.com/en/release-notes/live-12/). That is the right way round, and it is cheap only if songs say from the start which version they have.
- **Channels.** LMMS has worked on leaving its fixed pairs in [a change to 168 files](https://github.com/LMMS/lmms/pull/7459).
- **Plugins.** Ardour argues [against processes of their own](https://ardour.org/plugins-in-process.html): it reckons that 384 plugins would spend 8 to 23 ms of every 1.3 ms switching. We ask side by side and wait once, and [measured](decisions/0002-plugin-isolation.md#many-plugins) about 4 µs for each plugin. Scaling that average to a hundred gives 0.4 ms, and to 384 about 1.54 ms. These estimates give no bound on the slowest block or on other computers.
- **Export.** Pro Tools needed [a new engine and a new plugin format](https://www.soundonsound.com/reviews/avid-pro-tools-11) to export faster than real time.
- **The interface.** An Ardour developer puts a change of toolkit at [two to three years](https://discourse.ardour.org/t/gtk4-gui-for-ardour/111828). Only our desktop package knows ours.

## The song file

**Which file Save can replace.** Keep the hash of the exact song
bytes read or last written. The private recovery record can carry
this hash in `revision`. A path still locates relative sounds even
when the song there has changed. Only a matching revision gives
a recovered song its Save destination and its saved Undo step.
Keep the hash out of the published song format.

**A refused take.** A private take label may record why the full take
could not be written and the identity of its last verified checkpoint.
Live checkpoints have their own numbers. Tie one to the finished take
only when that run ends with that particular take. A successful write
of the whole finished take inside the song supersedes the live
checkpoint. Mark this case explicitly and require the finished take's
own number, start and duration. A matching number alone proves nothing. Never infer a match from file order, a date, a similar
name or a missing file. The link cannot open, delete or own a recording.

**Repeated notes in a long take.** Only the private recovery writer
uses `note-copies` in `needs`. It may write a clip id in place of
its `notes` array. Save always writes explicit arrays, so merging
two saved songs cannot turn a copy into a linked edit. Read the id
as a private copy of that clip's explicit notes, numbers included,
regardless of file order. Each clip keeps its own id, name, length
and high-water mark for numbering. Editing one leaves the others alone.
Without `note-copies`, a string is still a damaged list. Leave those
notes out and report the repair. A checkpoint must need no repair.
Write an array when the notes differ, even by one number or release.
Only plain, certain notes without extra fields can be copied this
way. No copies of copies. [Bound the expansion](SECURITY.md#2-parsing-is-bounded)
before making any copies.

- **Parts are found by id.** An id is 64 random bits, so parts that two people add to two copies are different parts. Lists can be reordered, merged or edited by hand and mean the same. If two parts have the same id, because someone copied one, the first keeps it. Tracks, devices, clips, scenes, controls, placements and sends have one. A note and a cut have [a number in their clip](proposals/contracts.md#the-number-as-built). If two people each add a note to a copy, both have the same one. Then the first keeps it and the other gets a new one. Bar changes are known by time. Points in a lane and tempo changes are ordered within each beat. Extra fields follow the point through a move or deletion of its neighbor.
- **What is turned is said in one way:** `{"part": …, "what": …}`. The part has an id, and what about it is a name for a device of ours, and the plugin's own number for a plugin. Lanes and pads say it like this, and so will modulation. The master is the part `0000000000000001`. A setting has one lane. If there is nothing like it, or it has a lane already, the lane is quiet, and the song plays. The program has the same thing as an `Address`, with one edit that sets a value at it: `volume`, `pan` and `muted` of a track or the master, `volume` of a send, and any setting of a device of ours. An address of something that is gone does nothing. An automated fader and its knob turn the lane at that address.
- **A pad refers to two settings on its own device.** The optional
  `xy` field holds X then Y. Each is the same name or plugin number as
  `what` above, or `null` for an unassigned axis. For example,
  `["pitch","decay"]` on Kick and `[10,null]` on a plugin. With no
  field, use the first two knobs of our device and none on a plugin.
  Read the values from the controls themselves. A saved assignment
  cannot add a lane, load a plugin or change a setting on open.
  Keep a missing setting in its place. An unreadable field stays in
  the file. Report it as kept, leave assignment disabled and let unrelated
  edits pass the strict Save and recovery checks. [Tested](reviews/2026-12-29.md#a-device-the-reader-only-partly-understands).
  Assignments have no effect on signal routing or latency.
- **A number can be reused.** If VST3 reports a [change of setting numbers](SECURITY.md#3-plugins-are-contained-for-reliability), leave the saved state and lanes alone. Stop the instance and say why. We do not translate old numbers yet. Tested with a simulated VST3 in its own process. Both halves reported the change in separate runs. After each refusal, Save As and reopen kept the six state bytes, the old number 7 and both points. Export named the missing device and the reason.
- **What is listened to is said in one way too:** `"inputs": [{"part": …, "into": "key"}]` on the device that listens. That is the end of a track's devices, before its volume. For plugin connections the [port and tap](proposals/ports.md) go beside `part`. A ducker hears only the first entry marked `key`, wherever it appears. Write it first, keeping the others in order. If a known track is removed, drop its references. If its key goes, drop any other keys so none can take its place. If the key already pointed to nothing in the file, named an unknown port or could not be read, keep the input, report it and hear nothing on that key. When [repairing feedback](timing.md#groups-returns-and-the-master), write `port: null` on the disconnected key. Keep its source id and other fields. The null port cannot start playing, even if the original path later becomes possible.
- **Sounds are files beside the song,** in a folder called `Sounds`. The song has the hash of each, so another file with the same name is never played by mistake, and a clip counts in frames of the file. The song never says where on somebody's computer a file came from. [Sound in clips](proposals/sound-clips.md) has what a clip says of them.
- **What a recording has lost is said by its sound,** as `"lost": [{"from": …, "frames": …}]` in frames of the file. The file never changes, so [every clip that plays it](proposals/takes.md#where-a-recording-lost-sound) finds its own marks, whatever was done to it.
- **The version number means that something old has changed its meaning.** From the first release on it should hardly ever go up. Anything new that a song can't do without goes into `needs` by name, such as `"modulation"`. A program without it says so. It never plays the song without them. [Version 4](proposals/contracts.md#format-version-4), of 26 December 2026, is what all of that counts from. A song with beat maps needs `beat-map`. Keeping pitch adds `stretch`. A slice bank or a fixed slice with an end needs `slice-pads`.
- **Split pieces can continue.** Only a placement marked `continues` can carry a held note across a boundary. The [matching rule](proposals/editing.md#split-trim-slip-and-loop) uses clip identity, time and phase. Two placements that only touch are two.
- **A note can say when it came among others on the same frame,** with `press_order` and `release_order`. Each is an optional whole number from 1 to 65,535. It orders gestures on this track. It is neither a note id nor a time offset. The number travels with the note. [The timing rule](timing.md#several-keys-on-one-frame) also defines ties.
- **How a sound is read is described once,** in the program and in the file. A [`reading`](proposals/contracts.md#a-reading-as-built) has the sound, where in it to begin and end, the direction, speed, gain and fades. A cut has one, and so has the outgoing side of its crossfade. The same rules say what both of them play.
- **Places in a reading at its own speed are in frames of the file, times in seconds.** Both are exact fractions. So a [chosen part, its direction and its fades](proposals/sound-edits.md) mean the same whatever rate the song had when somebody chose them. A placement still refers to the clip. Copying or splitting cannot bake a new sound into the file. Prepared table indices belong only to one engine configuration and never go in a song.
- **A beat map is a part of the song.** Each of its anchors ties a beat of the recording to a whole frame at the map's sample rate. A [reading that names one](timing.md#beat-anchors) stores both ends in beats. A split or duplicate shares it. Make independent copies it under a new id. The sound of this reader belongs to `beat-map` in `needs`.
- **A recording can say where it started.** The optional pair
  `recorded` names one Capture by a fresh id and the signed frame of
  the take at file frame zero. Compare starts within that Capture
  when linking microphones. This is an editing guard. A file's
  recorded samples and any existing map play without consulting it.
- **Keeping pitch is a choice on the shared map.** A song using
  it needs `stretch`. Save [the method and version](timing.md#keeping-the-pitch),
  cents, recording length and ordered attacks with their shifts in both
  directions. Save any correction at a captured return with the reading
  it belongs to. A copy keeps the choices. Reopening, exporting only one
  microphone or losing another input must never trigger a new analysis.
- **A [slice bank](proposals/slicing.md) names tracks and clips by id.** Each hit has an id for a controller, a length and a list of track and clip pairs. A rest costs no pair. The Arrangement splits share the old clips. A hit and its captured performance share new ones. A bank can go away without changing what was captured.
- **Gain belongs to each cut,** and to either side of a join. Store [`gain_tenths`](proposals/gain.md) and omit zero. A level change alone leaves an ordinary cut free to play longer if the tempo slows.
- **A changed speed is a reading of the original.** Store [`speed`](proposals/varispeed.md) as a reduced fraction in a string. Each part is a positive 32-bit integer. Omit the denominator for an integer and the speed for one. The range is 1/2 to 2. `from` and `to` stay places in the file. `advance` and both fades are times that are heard. Keep all of them with the cut through Capture and Save.
- **A crossfade belongs to the incoming cut.** Its `join` has the [other reading](proposals/crossfades.md) and the distance between the two origins in quarter notes. It uses one ramp. Both readings travel with the incoming cut even when the earlier clip is gone. Two ordinary adjacent cuts have none.
- **A comp has one list of picks.** [Take lanes](proposals/comping.md)
  belong to the clip by id. Linked microphones share the choices.
  Their current readings are the ordinary numbered cuts. Save every
  lane's file even when no part of it is selected. Both sides of
  a join use positions inside their pass. The preceding piece is
  determined in playback order. Beat anchors on a phrase keep its
  linked microphones together. Keep pitch requires equal file lengths.
- **A take can outlive an import.** Match launches by clip id. On removal
  keep the interval already handed over and the source for it, including
  a join's outgoing file. Only Capture can bring those parts back into
  the song. A private take label lists the WAVs its passes borrow by
  content hash. No history step or vacant slot can stand in for that
  ownership. [Tests and limitations](reviews/2026-12-27g.md).
- **An overdub makes a new source.** An ordinary launch follows the current clip. An overdub keeps the original file frame and extra fields on each piece it used. Unknown fields on a note travel with the key press that began it. Ending that note with a new press does not copy the fields to the new one. [Tested](reviews/2026-12-26b.md).
- **A damaged `needs` is no reason to refuse a song.** Every whole name in it counts, and one that we don't know still refuses it. If it is no list, or has something in it that is no name, the song opens and says that something it needs can't be read, because it may sound different without it. That stays in the file as it was, so that a newer program can still see it, and it is said each time until then. If the song also needs something by name, keep a damaged string inside a list of its own. Otherwise saving it could turn that string into a requirement.
- **Saving must never activate a damaged map, bank or binding.** Preserve a single object in place of the expected list exactly. When the player adds a valid member, keep the old value under `unreadable` in a separate list entry so its id can never become active by saving. [Tested through four readings](../crates/project/tests/slicing.rs).
- **Numbers keep their value.** Tested the stored value of every position of a 16-bit controller after saving and reopening. Tested a setting of 12/127 in both directions between host and worker, with the JSON features of each build. Unknown numbers keep their digits, even beyond the range of a 64-bit integer. The [reader refuses one reserved field name](SECURITY.md#2-parsing-is-bounded) to keep a JSON object from turning into a number.
- **Anything new that can be left out** needs no announcement. Keep it with the part that it was on. An unreadable slot or pad action stays dormant on a round trip. A Launcher action belongs to one scene and track together. A move carries its extra fields to the new pair. A second reference to the clip has its own fields. A kept action blocks move, copy, new clip and file drop. An explicit Stop or Back to Arrangement replaces the action and its fields. Undo brings back both.
- **Repair what we can on Open.** What refers to nothing, can't be played or can't be read is left out or set back, as little of it as possible, and the window says what that was. A lane that turns nothing or what another one turns, a pad for something that isn't there, an input that leads nowhere, a sound in a clip that can't be read or played, and a pad or a slot that can't be read do nothing here and stay in the file, because a merge can bring back what they meant. They are said each time the song opens, and are no reason not to save it. The window has no way to delete them yet. Refuse a wrong format or version, unknown requirement, unsafe or incomplete input and damage that still fails validation after repair. Examples include ambiguous rack ids, invalid copy references and a [cycle through missing ports](../crates/project/tests/ports.rs). The first save keeps the damaged file as `.bak`.
- **Saved files are part of the tests.** `crates/project/tests/songs` holds songs, a recovery record and takes as the program wrote them, and [what they sound like](proposals/contracts.md#a-song-with-everything-in-it). They are there to notice a change that nobody meant. From the first release on, the songs of each version stay as they are and are never written again by a newer one, because then they would prove nothing. `4-keys.txt` indexes the fields in selected examples. Seven of thirteen public capability names occur there. [Six are missing](reviews/2026-12-29.md#what-the-next-work-needs), as is the optional `xy` field. `note-copies` is a separate, private capability. Decide whether a new field needs a named capability.
- **Only one place writes.** `format.rs` in `crates/project`. Inside the project, controls and slice pad hits refer to ids, while send destinations and scene launches use positions. A build resolves the routes to positions. The playing rig also keeps [identities for live edits](../crates/headless/src/part.rs).

Tested with 3,400 songs that were damaged at random, and with 400 pairs of songs that two people changed at random and a plain merge put together. All of them open.

[Our devices](proposals/controls.md) keep the resting value in
the device. For a plugin, keep a known base in the lane since
the plugin may remember its last automated value. The window offers turns only for a named
parameter of a known sound. The raw project edit can also store
an unknown field. [Tested with Kick](reviews/2026-12-29.md#two-knobs-in-a-plugin).
Keep the small
numbers that the processors use out of the file. A new knob,
a new lane on one or an explicit base needs `device-controls`.
Keep a control that is unknown to this engine for one that knows it.

A second lane for the same control is kept without a live address.
Preserve the address and its unknown fields under `duplicate`, leaving
`turns` absent. Even when the first lane goes or a new one takes its
place, opening a song cannot turn an old duplicate back on. Similarly,
a pad for a missing lane of a device that is present keeps its target as
`unbound` instead of `turn`. Adding a lane later does not map a knob.
For two readable mappings of the same physical trigger, the first
works. Keep each later mapping whole under `duplicate`. Its fields
must never replace fields on the working mapping. Removing the
first leaves the others inactive.

## Saved pieces of automation

A surviving [piece of a line](timing.md#keeping-part-of-a-line)
needs `line-parts`. Store `source_line` on the step that starts the
piece. It has four entries in order. The offset from the beginning
of the original line and the full length are strings of exact quarter
notes. The two original values are numbers. For example the middle
half of a sweep from 0 to 1 over two beats starts at 0.25 and has
`["1/2", "2", 0.0, 1.0]`. Check both ends against the steps before
using it. A damaged source leaves the visible points and a line
between them. Ordinary points keep their existing representation.

## [Mixer lanes](proposals/mixer.md)

The id of a track, send or the master is the part of the
address. One node after the track's last device hears its lanes
and its sends' lanes. It makes all its outputs on the same frame.
A change of latency downstream moves the wait, never the turn.
The order of sends determines output ports in that graph only.

## One long lane

`cargo run --release -p model --example automation` times the work of
preparing one lane on the control thread. A ramp changes direction
every 320 frames. The device gets a value every 64 frames. We timed
96 blocks of 64 frames at 48 kHz and 120 BPM, then did the same from
the middle of the lane. The example checks the frame numbers outside
the timer.

**Measured on 26 December 2026.** Median of five run medians on an M2
Pro, in microseconds per block. The old player visited every point on
each pass. The new one searches for [the two neighbors](timing.md#controls)
and keeps the points between them. A turn only replaces changes from
its frame on.

| Points | Start before | Start now | Middle before | Middle now |
| ---: | ---: | ---: | ---: | ---: |
| 256 | 23.71 | 0.63 | 23.75 | 0.67 |
| 4,096 | 369.54 | 0.71 | 370.21 | 0.79 |
| 16,384 | 1,460.50 | 0.79 | 1,474.54 | 0.83 |

The slowest new block across these runs took 5.59 microseconds or
less. This leaves out the plugin, sound card and cost of the edit.

## A thousand of everything

`cargo run --release -p host --example large` measures what a very large song costs, step by step. Measured on 25 December 2026 on a Mac mini (Apple M2 Pro), with 200 tracks, 800 devices, 2,000 clips and 200,000 notes:

| | |
|---|---:|
| One more note, until the engine has the new song | 0.6 ms |
| Two hundred more, each a step to undo | 30 ms, and next to no memory |
| Writing the song, 20 MB | 39 ms |
| Opening it | 110 ms, and 52 ms to work out what it plays |
| Offline rendering of 256 frames of our own devices, on one core | 4.5 ms, and there are 5.3 |
| The same with three helpers | 2.1 ms, and 2.7 at worst in 300 |
| Working out what the window shows, with 64 tracks and 24 scenes, without painting it | 0.7 ms |

`cargo run --release -p host --example edits -- TRACKS` measures how long it takes until an edit is heard while the song plays. On the same computer, with four of our own devices on every track:

| | 20 tracks | 100 tracks | 200 tracks |
|---|---:|---:|---:|
| Delete a track | 30 ms | 40 to 50 ms | 60 to 70 ms |
| Undo that | 90 ms | 210 ms | 520 ms |
| Add 85 ms of latency to the song | 360 ms | 960 ms | 1.7 s |

Before devices played on, the first line was 2 s, 14 s and never. With 100 tracks the sound stays within its time while this happens, apart from a buffer now and then. With 200 it is busy for over 80% of its time already, and many buffers of 256 frames take too long while both engines play. No note was late with any of them. The thread that stands in for the sound card has no right of way there, which the real one has.

Offline rendering was measured while the computer was busy compiling, at the pace of a sound card. More than three helpers did not make it faster. The player still has to carry sound from device to device.

## Sound

- **A device never changes its sound.** Its version is in the song. A test holds the exact sound of the first versions, and it runs natively and in WebAssembly. The absence of `sound` still means 1. New instances of Drive write 2 for the [initial oversampling mode](timing.md#changing-latency). This does not enable version 2 of any other device. On a
  plugin the field describes how we host it. It says nothing about
  the version installed on the computer. Preserve an unsupported
  device, its role, state and automation. Leave it out of the list
  of workers. As for any other missing device, the instrument is
  silent and the effect lets its input through.
- **Keep arithmetic repeatable.** Addition, multiplication and square root round to the precision in use. Preserve operation order. Use `libm` for functions such as sine and logarithm. Clippy checks those calls.
- **No randomness without a seed that is in the song.** [Note chance](../crates/timing/src/rolls.rs) uses the saved identity of the draw and the turn. [Tested against a written rhythm](../crates/headless/tests/tempos/chance.rs).
- **32-bit floating point between devices.** Finite values can exceed full scale. Small contributions can round away and large ones can overflow. A [nonfinite output](../crates/engine/src/seat.rs) silences the device and reports a fault.

A worker checks the automation list again between blocks on a
state restore, on a CLAP parameter rescan and when VST3 reports
changed parameter information. A `Settings` report replaces the
whole list and clears cached wording. Changed values alone do
not replace that list. Declaring a change of VST3 ids still stops
the instance.

Only the processor that plays a piece may report [editor turns](timing.md#turning-a-knob-in-a-plugin)
for that piece. Its ticket identifies the device, its track clock
and the lifetime of this performance. A gesture ends with that
instance. The song keeps ordinary lane points on Capture. A
snapshot of the plugin and the setting last touched for Automate
remain separate.

A plugin's running number belongs to one device. Moving it
keeps the number. Adding a copy never gives it the original's
worker, pending turns or saved state by accident. Assign the copy
a fresh number and read any state supplied for it separately.
[Checked through a save and reopen](../crates/project/tests/plugins.rs).

## Racks

[Racks](proposals/racks.md) are devices with their own sound version.
Version 4 songs that use them require `racks`. A track keeps a single
ordered list of devices, including the master. A header of kind
`instrument rack`, `note rack` or `effect rack` has a `rack` with
`layers` in the order in which they join. Each has an id, a name, the
inclusive ranges `keys`, `velocity` and `selector`, and a semitone
`transpose` for a note chain. Every direct child names its `layer` by
id. Write the header, then all of each chain in order, doing the same
for nested racks. Devices outside a rack have no layer. Reject an
orphan, re-entry, unusable range or misplaced instrument before
preparing devices. Never flatten a rack that cannot be read.

A rack has the same stable address for a selector as any other device
has for a knob. Layers also keep their ids on a move. Compiled node
numbers, plugin worker numbers and the destinations of held keys do
not describe a saved sound. See the [timing contract](timing.md#racks)
for admission, order, gain and limits.

### Sampler

A version 4 song which uses a `sampler` device requires `sampler`.
`sound` on a device is still the version of the instrument. Its
`reading` is a [selection](proposals/sampler.md) with its own
`sound`, the id of the file in the song. The selection is in
original whole frames, with an optional exclusive end, direction,
speed and gain. Only plain readings can play on an instrument.
Keep an unreadable field intact for saving. Without a playable
reading the sampler is a missing instrument. It can never become
an effect. An unknown version has the same rule. An intentional
empty sampler can wait for a sound.

A sampler set aside on opening stays silent until replaced or
removed. Otherwise changing an earlier track can enable it and
silence a later instrument at the next Save or recovery. Keep the
original `reading`. If it would now play, add `reading_held: true`
beside it and require `held-samples`. Reserve the field on this
version of the sampler. Its presence always holds the selection,
even when its value is damaged. Count only active readings against
the 8,388,608 frame limit. Keep identifying the affected track on
every open. A rack cannot carry a held selection.

`root`, `tune` and `one_shot` are ordinary addressed controls.
Every strike has its own [clock](timing.md#sampler). Playing clips,
playing samples on keys and keeping files for saving are three
different questions. A sound referenced only by an instrument
must still be available at rest, in a recovered song and to export.
A clip that nobody placed still owns its sound.

### Rack files

A [saved rack](proposals/racks.md#save-a-rack) is one family, in a
JSON object with `format` equal to `rack`, `version` equal to 2 and
`devices` written as in a song. The first device is the rack and
has no parent. Write plugin state into its device. Do not include
song lanes, controller assignments, track inputs or extra outputs.
Keep unknown devices and fields inside the family. Check the layout
and that every route points inside before assigning fresh ids in
two passes. On both read and copy, allow for a track in the
song's array of tracks. A device inside it takes five of the
reader's 127 levels of objects and arrays. This also applies to a
rack copied from the master, where one more level would fit.
Check the expanded layout again in its new home. A
note rack can stand alone in this file. In a song it needs an
instrument.

When a device plays a sample, include a `samples` list. Each
entry has a local `id`, `name`, `rate`, `frames`, `hash`, `pcm` and
optional `lost` intervals. Use standard padded base64 for pairs of
little-endian binary32 samples, left then right, in file order.
The hash is that of the [ordinary floating-point WAV](../crates/sound/src/wav.rs)
made from those frames at that rate. No other bytes of the source
file travel with them. Only the chosen interval, rebased to zero.
The device reading names that entry and plays it all, with its
own direction, gain and speed. Share an entry between devices
selecting the same interval of one sound. Give each entry a new
id on each recall. A file with the same bytes can serve several
ids. The origin of a recording, its path and its Capture number
do not belong in this file.

### Macros

In a version 4 song with the required feature `macros`, a rack can
also have an ordered list of `macros`. Each has an id, a name, a
resting `value` from 0 to 1, and zero or more `routes`. One route
has an id, a destination `part`, the name of `what` it turns and
signed `low` and `high` amounts. The source is the enclosing macro.
A lane turning a macro names that macro's own id and `amount`.
Save no derived or heard values. Keep unfamiliar fields on both
the source and the route.

A rack may refer to its own selector and to built-in knobs inside
it, including the selectors and macros of nested racks. Look up
destinations by id. Never substitute a neighbour. Keep an absent or
unrecognised target dormant. A reference to an existing part outside
that scope, a duplicate source and destination or a cycle is a bad
song. Deleting a destination also removes its routes. Moving it
within the rack keeps the addresses. Undo restores both sides.
The [clock and bounds](timing.md#one-macro-several-clocks) apply
to live playback, Capture and export.

## Channels

A frame has two channels. Keep it that size in each processor.
Use several aligned inputs and outputs when a device needs more.
A wider speaker arrangement made of several pairs is still a
proposal. The pairs below are separate audio connections.

[Additional plugin ports](proposals/ports.md) share one request,
one clock and one latency. Only connected pairs need history in
the engine. Mono travels as a pair too. Main stays first and each
additional pair keeps its place until a new graph and worker
agree on every active port. The worker checks both native lists
after restoration, even when a VST3 plugin refuses an arrangement.
A song with an additional connection requires `audio-ports`.
A device input names the track it hears. A track input names
the device that supplies an output. Both references use stable
part ids. The receiving track owns the order in which outputs
are added. [Damaged and duplicate connections](proposals/ports.md#keeping-a-connection)
remain in the song.

A CLAP port follows its id. A VST3 bus needs its position, name,
width and role to agree. Control voltage stays out of audio.

**Tested** with [both engines](../crates/engine/tests/engine/remote/ports.rs),
[all eight extra pairs each way](../crates/plugins/src/link/tests.rs)
and [both formats of the test plugin](../crates/plugin-worker/tests/ports.rs).
Reusing a slot, stopping a processor, and handing it between two
engines have separate tests. Installed plugins remain untested.

## Before adding something

1. Can a file, a plugin or a script see it? Then it is for ever, from the first release on. Write down here what it means.
2. Does it refer to another part? By id.
3. Would an old version of the program play the song wrongly without it? Then it goes into `needs`.
4. Does it make or change sound? Then it has a version, and its sound is pinned by a test.
5. Does it work while the song plays, while it is stopped, and in an export, the same way?
6. What does it cost with a thousand of them?
