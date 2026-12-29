# Recording sound

**Status: built on 25 December 2026,** as far as this step goes. What can't be changed later was decided here first. How a recorded frame finds its place is in [the timing contract](../timing.md#recording-an-input).

## What it is

A track can listen to an input of the computer: a microphone, a guitar, a synth on two channels. While the song plays, what comes in is part of what is played, like keys that are pressed by hand. `Capture` keeps it.

So there is no Record button, and nobody has to decide beforehand that this is the take. Choose an input, play the song, sing. If it was good, press `Capture`. If the song loops, Capture keeps the last completed pass with changes, or the current one if none has changed. After Stop [the other passes can be captured too](takes.md#passes-of-a-loop).

| | |
|---|---|
| **Choosing an input** | opens it, and the track shows how loud it is. Nothing is written yet. |
| **Playing** | writes it to disk as it comes in, with the second before, because people come in a little early. The transport shows a red dot and how long it has been. |
| **`Capture`** | makes a clip of it, with everything else that was played, in one undo step. |
| **Choosing `None`** | closes the input. The computer shows that nobody listens any more. |

Which input a track listens to is not in the song, because it says something about the computer that the song is on. It is forgotten when the program ends, so nothing listens until somebody asks for it.

## Many passes

The next punch can reach back through a held note to the start of
its placement. A placement that has already ended cannot be touched
again. Set it aside and consider only what can overlap the next punch.
This keeps the first pass from being scanned once for every later pass.

**Measured** with `cargo run --release -p model --example passes`
on an M2 Pro at 48 kHz and 174 BPM. Two inputs record a one-bar loop.
In the larger song each of 62 other tracks has eight clips with 16
notes each, and four lanes with 16 points each. The example checks
the tape numbers and the exact file frame at the last return.
These are milliseconds to select the last complete take in memory.
Compare with `22b47a6`, alternating which build went first.
Each median is over five medians of seven calls after one warm-up.

| Tracks | Passes | Before | Now | Slowest now |
| ---: | ---: | ---: | ---: | ---: |
| 2 | 512 | 33.52 | 0.87 | 1.06 |
| 2 | 1,024 | 131.06 | 1.77 | 2.02 |
| 64 | 512 | 45.68 | 13.18 | 15.72 |
| 64 | 1,024 | 153.73 | 26.01 | 26.49 |

The studio normally stays 50 ms ahead. This measures one part of
its work. It excludes the device, disk, plugin and window.

### A key held over the returns

If a single note already spans the placement, another pass inside
it has to replace the same clip. When reading back one continuous
recording, write those passes together. Each return keeps its own
file frame. Stop grouping before the limit on cuts could be reached.
[Tests](../../crates/model/tests/performance/recorded.rs) check the
old file on both sides, fields on the file and note, and each pass.

**Measured** as above against `fbbae6b`. Both tracks have a Launcher
note held from the start to the end of the recording.

| Passes | Before (ms) | Now (ms) | Slowest now (ms) |
| ---: | ---: | ---: | ---: |
| 128 | 3.21 | 0.12 | 0.16 |
| 256 | 11.25 | 0.23 | 0.26 |
| 512 | 40.60 | 0.44 | 0.48 |
| 1,024 | 151.69 | 0.87 | 0.95 |

Capture of the whole Arrangement keeps every earlier clip and its
number. It can still take time proportional to the square of the
number of passes. So can changing inputs or holding a chain of
shorter notes across successive returns.

## Changing the input during a take

The recording reaches the surrounding bar lines within its pass. Change
channels or inputs in a bar and the clip keeps both recordings. The
first can include its lead-in. Each new one begins on the exact frame
of the switch. A gap between them stays silent. Undo removes the whole
Capture in one step.

Removing a track ends its tape before the show lets go of the track.
Undo starts a fresh tape if the song is still playing. The first cut
ends at removal. The new one starts where the input resumes. Do not
play the lead-in from the time the track was gone, even across a bar
line or with another track still listening. Keep the earlier tape
until the run ends. A live Capture may still be undone.

**Tested.** At 48 kHz send 76,800 frames, remove the listening track
for the next 76,800 and restore it. Close and recover. Check the ends
of the cuts and count marked frames in the saved audio. The first and
last sets of 76,800 survive. None of the middle set plays. This covers
all six buffer sizes for a single listener. At 256 frames it also
covers a shared input and a live Capture.

Only a pass that reached the recording gets it. Start part way through
a short loop and stop before it comes round again. If none of the
completed passes changed, Capture keeps that first partial recording.
The earlier passes cannot claim it just because they share a bar.

**Tested with simulated inputs.** At 48 kHz in 256-frame blocks,
switching from stereo to the second channel after 71,936 frames kept
every stereo frame up to that point and each of the next 71,936 mono
frames. We saved and reopened, both directly and after recovering the
uncaptured take. The files matched the supplied samples bit for bit.
A separate one-quarter loop kept 12,032 recorded frames after a late
start. No microphone was opened.

## Recording over held notes

A held chord can start before the first recorded bar and last beyond the
last one. Keep it in one clip, even if that means including more bars.
The recording still replaces just its own bars. Keep what played before
and after, including the original sound's file frame, offset, direction
and extra fields. End the tape at its own boundary even when no other
sound follows.

Tested at 48 kHz and 120 BPM with a key held from quarter 3 to quarter 9.
A silent tape on the middle bar used to produce an extra kick on both
bar lines. The [playback and export checks](../../crates/headless/tests/sounds/held.rs)
cover both engines, the mix and the stem. [Two punches](../../crates/model/tests/performance/recorded.rs)
through a sustained chord keep all three parts of the old sound.
An audio recording keeps the exact start, length and extra fields of
each note. This includes two short taps which round onto one frame at
a different sample rate. [The tests](../../crates/model/tests/touch.rs)
also cover an overdub on another pitch and a new strike at the exact
end of the pair.

When building a clip for an overdub, refuse more than 65,536 existing
note events or sound cuts in one new clip.
A refused recording follows the recovery rule below.

## When it was played

What counts is what the player heard at the moment that they played. If the kick on beat 2 came out of the speakers while the string was plucked, the pluck belongs on beat 2.

Sound cards say when they took a frame in and when one of ours comes out, by the clock of the computer. On a Mac both are the moment at the edge of the hardware. The way from there to the air is what the device and its stream say of themselves, and has to be added. **The library that we use gets this wrong:** it adds the length of a buffer that is counted already, and leaves out what the stream says. With a USB microphone and the built-in output of a Mac mini that would put a recording 5 ms early. So we ask the system ourselves.

**Two devices have two clocks.** 100 parts in a million is common, which is 18 ms after three minutes. So both are measured against the clock of the computer for as long as it records, and a straight line is laid through each. If they are less than half a frame apart over what is captured, and run at the same rate, the file has exactly what came in, to the bit. Otherwise it is brought to the time of the song in one go, with the filter that all sounds go through.

Its frames are numbered like those of the performance. The sample that came in while frame `q` of the song was heard is frame `q` of the tape. On [a nudged track](../timing.md#recording-an-input), Capture subtracts the offset in frames before finding where to place it. The tape, and the marks of lost sound in its file, stay on their own clock. A later nudge moves the captured voice with the track.

What a device says about itself can be wrong. Measuring the way from the output to the input with a cable would find that out. It comes later.

## What is on disk

- **A tape** is what comes in, as it comes in, in a WAV file of its own beside the unsaved work. A separate writer checks for work every twentieth of a second and updates the length twice a second. Every five seconds it asks the disk to flush. These intervals can stretch if the writer falls behind. Between it and the sound card is room for ten seconds. Store samples in order and keep the time of each buffer separately. Even at 32 frames a small callback then takes only its share of that room. After Stop, give the writer two more seconds before changing buffer size. The next run ends the tapes of the one before at once, so that none hears two runs.
- Beside it is a small file with the moments that belong to it. With both, a tape whose program has stopped can be captured in the next one, like the notes of that take. The moments count frames of the song at the rate of the output that it was heard on. The record has that rate, in the sound that stands in for the tape, and the take is played at it. The output of today can have another.
- If frames are lost on the way in, silence takes their place, so that everything after them stays in time. Once the recording is over, how long that is and in how many places is said. If it stopped by itself, only the reason for that is said. [Where it was](#where-something-is-missing) is kept beside the tape.
- **When the disk is nearly full** it is said while there are ten minutes left. With one minute left it stops, and what was written stays.
- Each Capture gets a fresh file, even while a tape is still running. It has two seconds more on either side if they are there. The writer gives a complete private file its name with a hard link. If that fails, the tape stays. Equal copies can share one file by hash.
- The keeper checks that the song and the take can be opened from the bytes it will write. This runs on the keeper thread. If either would need repairs, keep the previous copy and report the failure.
- Every finished take is [kept until it is captured or discarded](takes.md#what-is-built), with its tapes. A tape that two takes use stays while either needs it. Closing the song removes the tapes of takes that were discarded or are in the song. Until then Undo can want them.
- The captured song takes over from the take in recovery in one step. A missing tape stops Capture and can be put back. A tape or WAV that nobody needs goes only after the keeper has replaced or removed its previous copy. A failed write leaves the files for another try.
- Undo can still need a file from an earlier Capture. Save copies what the song uses into `Sounds`. Only a verified copy can take the place of the private WAV. Closing leaves the last copy of any sound that could not be saved.

A file that was cut off is read as far as it goes, whoever wrote it. Many recorders write a length of 0 until they are done. In the small file, a last line without its end says nothing, because its number can be cut off too.

### Where something is missing

A line `lost 48000 480` in the small file means that 480 frames of the tape are silent from frame 48,000 on, because they never arrived. It is written before the silence, so a tape whose program has stopped still has it. `Tape::lost` says which frames of the song that was, for any part of it. A tape from before 26 December 2026 has no such lines, and opens as one without gaps.

- **The bound.** 4,096 places are kept for each tape, which is 64 KB. That is more than an hour with one gap in every second. After that every gap still gets its silence and its line, and counts towards the length and the number that are said. Only its place isn't held in memory, and whoever asks about that part is told that there can be more.
- **Who asks.** [The take, its passes and the clip](takes.md#where-a-recording-lost-sound) show it.
- **A damaged file.** A place has to come after the one before it and is cut off where the tape ends. No length in the file is ever used to make room.
- **Only the clock decides.** A buffer whose time is more than 24 frames after the end of the one before it follows a gap. Silence that arrives is none. Each buffer is compared only with the one before it, so a clock that drifts never adds up to one.

**Tested** in `tape/tests/world/gaps.rs` with timestamps made by the test: the edge of the 24 frames to a nanosecond at 44.1, 48, 96 and 192 kHz, clocks that are up to 1,000 parts in a million slow, and callbacks of 1 to 4,096 frames that change every time. A gap of up to 24 frames is not noticed. A timestamp that is more than 24 frames late, with nothing lost, can't be told from a gap. **Tried once** in simulation at 48 kHz: one stamp that was 25 frames late put 25 frames of silence into a recording that had lost nothing. The line through the moments then moved the sound beside it by up to 12 frames, and by less and less over twenty seconds on either side. **Unknown:** whether real inputs ever do that.

## Edits after Stop

A launch used to put back the Arrangement of every track as it was at
Stop. A new phrase could disappear. Capture now keeps later edits outside
[the part the take changes](../timing.md#edits-while-a-take-waits).

If the take and a later edit change the same part, Capture leaves both
alone. Undo the later edit and try again. A long placement across a
boundary can require undoing changes to that whole track. Separate
changes between the first and last difference on a lane also count as
one interval.

The private recovery record normally has the song and the newest pending
take. [Older ones](takes.md#what-is-built) have files of their own, each
with the song that it was played on, and the record names
them. Only for an overlap it also has the song just before the
conflicting changes. Open the latest edits. One Undo of **Later edit** goes back to
the version that can take the performance. The song file stays the same. The same total size limit applies.
If the three copies don't fit, report it and leave the last copy alone.
A newest take that no version still in the record can hold gets a file as
well.

**Tested.** With a simulated performance, put another clip over the
launch and a later one at quarter 260. Close, reopen and attempt Capture.
The conflicting clip stays. Undo and Capture bring back the performance
and leave the clip at 260 in place.

### Removing a track or device

A take belongs to the tracks and controls that were played. After Stop,
Capture first checks that every line the take would change is still
there. If one is gone, the song and take stay as they are. Undo the
removal and try again. The check uses the id. Another track at the
same place or with the same name cannot receive the notes. An untouched
track can go.

While the song plays, Capture can still write the parts that are there.
The show keeps the removed parts for Undo. Stop and the private
checkpoint include those parts too. Reopen the recovery record and Undo
**Later edit** to bring back the tracks and controls.

Sometimes a player deletes a track and then plays a new one. No earlier
edit has both tracks. In that case a refused Capture offers the same
**Later edit** step without closing the window. Undo once and Capture.
Undoing **Recover** as well goes back to the previous history. A
recovered alternative can also undo other edits since the removal.
The two steps count against the usual history limit.

The alternative follows edits to a clip by its id. Shortening
a clip also wraps offsets on a removed track. Undo of a live
Capture can free a clip number for another source. Recovery keeps
the new source and its latest notes. Tested after Stop, while
playing and after capturing again.

**Tested in rehearsal.** Play two keys on separate tracks at each of
the six buffer sizes. Remove either track after Stop. Try Capture, save,
reopen recovery, Undo, Capture and read the saved song. Both keys
survive. Other tests cover a recorded input, a removed automation lane,
a live checkpoint and a replacement track.

## When Capture cannot write the take

A failed take and an untouched run must stay distinct. Keep playing on a
failed Capture. Say why it failed. Undoing a difficult edit and trying
again while the performance still runs can save the take.

On Stop, wait for this run's answer before offering a take. Keep the
last readable recovery copy, its WAVs, the raw tapes and their timing
files if the take cannot be written. The same rule applies if the show
cannot answer before close. A successful save or another performance
can continue in a separate recovery record. Nothing in that record can
delete the earlier one's sources. Takes from earlier runs stay in the
list. Capture never offers one of them in place of the failed one.

Recovery can offer the last complete checkpoint. It may be earlier than
the failure. Unsaved gestures after it cannot be reconstructed from the
tape. If there was no checkpoint, only the raw files of the performance
may remain. A [separate song copy](takes.md#recovery-after-a-refusal)
can hold later edits without claiming a take, even when the song and
performance together exceed the recovery file limit.
Without background recovery the recording folder is temporary.

**Tested** in `studio/tests/recording/refused.rs` at 48 kHz with
256-frame callbacks. An empty clip on another track at 32 + 1/2⁶⁴
quarters now keeps its original length. A stopped track that must come
back part way through a clip at 5 + 1/2¹²³ can still need a denominator
larger than the song can store. Tested retry, recovery after Stop, close
without another callback, a later good take, opening another song and
replaying the earlier audio. No test of power loss or real hardware.

## Privacy

An input is only opened once somebody chooses it, and the system asks for permission then. A track that listens always shows it, in the Launcher, in the Arrangement and in the transport, in every view. Tapes can only be read by the user. They say nothing about which device they came from.

## Hearing the input

[`Monitor`](monitoring.md) lets the player hear the input through the devices of the track. Clips keep playing. What reaches the recorder is the same raw input with the same timestamps either way.

## Not in this step

- Recording into a slot of the Launcher, counting in, punching in and out, putting several takes together.
- A take of more than 4 GB, which is three hours in stereo at 48 kHz, can't be captured. Its tape stays until then.
- Asking before the program is quit during a recording, which [DESIGN.md](../DESIGN.md) wants. Nothing is lost without that: the take is there the next time.
- Inputs on Linux and Windows are untested.
