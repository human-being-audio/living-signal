# A sample on the keys

27 December 2026. The owner chose Gate by default, with One shot
available. The other rules here are the proposed first sound.

The first job is to add the bite of a recording to the bass in a
rack. Put a sound on a track or beside an instrument in a chain.
Play its original pitch at C3. Move Root key to match a recording
that already has a pitch. Tune adjusts the sound without moving
the notes. Gate follows the player's fingers. Turn on One shot to
let a short hit ring out.

## What the key plays

Use one [reading](contracts.md#a-reading-as-built) in the device.
Keep a whole-frame selection of the original, direction, speed
and gain. The first sound version plays that selection from one
end to the other, once per strike. It uses no tempo or beat map.
Taking a source from a cut keeps the cut in place. The instrument
has its own endpoints. It does not take the envelopes, stretch or
joins of an Arrangement performance with it. Use the result of
[Bounce in place](bounce.md) for the sound of a performance.

Root key is a whole key from 0 to 127, initially 60. Tune goes from
−1,200 to +1,200 cents and starts at zero. One shot is off at first.
All three can have lanes, receive MIDI or be moved by a macro.
They take effect on the next strike. A turn on a ringing voice
would take a pitch path of its own, which the first version does
not have. See [the clock and voice order](../timing.md#sampler).

## Having the start ready

A long sound has no size limit here. The window for a sampler can
be anywhere in it and holds at most 1,048,576 original frames,
the same as a short sound. At 48 kHz that is 21.8 seconds. Refuse
a longer selection and say how to choose a shorter one. Never
shorten it in secret.

Prepare a copy of the selected frames and the lower-rate versions
needed for higher keys, away from the audio thread. This keeps a
high key within the same filter bound as any other. It also keeps
a sudden chord in the middle of a long file from depending on the
state of the disk. The selection and all its lower rates together
take at most twice its frame count plus 31 frames. Use the same
preparation for an export. A key at the original rate and pitch
takes its samples directly. Measure the cost with the filters in
use too.

## What has to survive

Keep the sound in the song even on an empty track. Give the clip
reel only what the clips play. A sample alone cannot tell
[Capture](takes.md) that a take is already in the song. A saved
rack has to carry the selected audio with it, even to another
song with the same file names. Keep audio outside the selection
private.

Test an octave below the root and an octave above it, a fractional
pitch, a retrigger and more voices than fit. Compare one strike
and a whole captured phrase on both engines, in the mix and in
stems. Load a rack twice, close the original and remove the rack
file. Check Undo and recovery. Ask a player to check the layered
bass by ear.

## A song that a take still needs

Undo can remove a track and its file together. A performance still
waiting for Capture can need both. Keep the file descriptions used
by every recovered instrument, even when choosing the clips and
the rest of the library from the other song. Use the file ids,
including distinct descriptions of identical bytes. The recovery
copy also has to fit the memory bound. If combining the old and new
tracks would exceed it, keep the song and the performance intact.
Say to capture the take before making that edit.

## Evidence

- [The reader](../../crates/sound/src/rate/varispeed/keyboard/tests.rs)
  checks independent pitch steps, direct convolution, the octave
  boundaries and alias rejection. At an eightfold step use tones
  both at 1/8 of the input rate and at 3/32. The first alone
  missed a deliberately wrong filter that still rejected Nyquist.
- [The instrument](../../crates/headless/src/sampler/tests.rs)
  checks voice and release order, including retriggering and
  stealing at the same instant. [The two engines](../../crates/headless/tests/sampler.rs)
  play a reversed 96 kHz original at 48 kHz, a selection in the
  middle of a disk recording and two layers with a shared sample.
  The launched phrase, reopened Capture, mix and stem are checked
  against the expected frames. [The callback](../../crates/headless/tests/realtime/racks.rs)
  is checked for heap activity, including all sixteen voices.
- [Studio tests](../../crates/studio/tests/sounds/sampler.rs) move
  a song with a sampler and no cuts, bounce a strike, undo the
  bounce and check missing files. [The worker tests](../../crates/studio/src/library/tests/samples.rs)
  hold the replies until after Undo.
- Measured in three release runs on one Mac at 48 kHz, in memory.
  Including the first filter setup, preparing 256 frames took
  19–21 ms. With filters ready, 48,000 frames took about 1.6 ms
  and 1,048,576 took about 35 ms. Reading one second of stereo at
  11.55 semitones and up, spaced by 0.025 of a semitone, took
  27–28 ms with eight readers and 57–59 ms with sixteen. The
  timing covered the reader alone with a nonzero checksum.
  Callback deadlines on a real sound card remain unmeasured.


### A bass and eight keys

`cargo run --release -p headless --example sampler_cost` strikes eight
keys over a bass every 2,048 frames. Let go 32 frames before
striking again. Each attack uses all eight fading tails. In Gate
those tails have already started. In One shot the new voices
steal the previous eight. The script checks for silent blocks and
engine errors. It compares all 1,052,672 frames, including warm-up,
between buffers of 64 and 256 frames in each mode.

Measured on a busy Mac, 27 December 2026, at 48 kHz. Timing only
the stage callback, the median for 256 frames was 164 µs. Neither
mode overran 5.33 ms in 4,096 callbacks each. At 64 frames the
median was 42 µs, with 23 overruns in Gate and 16 in One shot
in 16,384 callbacks each. A second run recorded the thread's
processor time as well as elapsed time. At 64 frames 33 blocks
exceeded 1.33 ms elapsed, none took more than 279 µs on the
processor. The slowest elapsed block took 4.98 ms and used 94 µs.
An independent thread doing only integer arithmetic also overran
48 times in 4,500 trials, never using more than 448 µs of its
1.33 ms. Scheduling on a busy computer can explain those delays.
The smallest reliable hardware buffer remains open.


## Taking a rack to another song

Save the chosen intervals, including for samplers inside another
rack. Both ends are private boundaries. Leave out neighbouring
frames, audio headers, paths and the identity of the take. Keep
[marks of lost sound](takes.md) within the interval, relative to
its start. Reverse stays on the device. Refuse a rack that cannot
carry its whole sound and leave the previous file intact.

The [second rack format](../ARCHITECTURE.md#rack-files) carries
these frames. Use the recording folder to keep each new file
through Undo, Redo and recovery. Save As collects those files
as for a bounce. Closing the rack file or deleting it after
recall has no effect on the song. Each recall makes independent
editable instruments.

**Tested.** The [file tests](../../crates/project/tests/rack_samples.rs)
include two directions, overlapping dropout marks, malformed data
with a matching digest and nested fields at the limit for a song.
In a [rehearsal](../../crates/studio/tests/sounds/sampler/presets.rs),
load twice, recover, save over a name collision and reopen without
the original or the rack. Compare the 12,000 frames taken from
inside a 1,200,000-frame file with what plays and what is exported.
A change of output rate, vault or song before completion discards
the incoming audio. A later recall at 44.1 kHz still keeps all
the original 48 kHz frames.

## Choosing the interval

Open *On keys* in Find sounds or for one piece of a clip. The
[interval](../timing.md#from-a-cut-to-the-keys) is in frames of the
original. Keep the first frame in, the last out and the waveform
in file order, including in reverse. The player can shorten a long
recording before it goes on the keys. Leave the whole file alone.

*Find sound* in the existing sampler replaces the selection.
*Edit sample* changes either end, direction, gain or speed. Keep the
same device with its notes, knobs, automation and rack assignments.
One Apply adds a track and its file together or changes the existing
instrument. Applying the same selection makes no new Undo. If the
player explicitly supplies a missing file with identical bytes this
can also restore playback without rewriting the notes. No other
file in the folder is tried.

Keep preparation and playback separate. Return the selection and
the original waveform to the editor. Only a request to audition
prepares an excerpt for the speakers, subject to the [same checks
as a browser audition](../SECURITY.md). Prepare the keyboard on
the reader before committing the edit. Undo or a later change can
need another reading. Cancelling while Apply is working abandons
its whole answer, including any newly chosen path.

**Tested.** Select across a wrap, a tempo change or a fractional
anchor in the [song](../../crates/project/tests/on_keys.rs).
In [rehearsal](../../crates/studio/tests/sounds/sampler/editor.rs)
compare both channels of a reversed excerpt, change output rates
mid-edit, cancel a waiting request, replace a file and keep a known
copy. With another song playing, check the mix and the export.
Compare an edit inside a 1,200,000-frame file to its original
frames. A song with the wrong file stays silent until the player
chooses the right one. Refuse after preparation if a take would
[lose its samples](../../crates/studio/src/studio/finding/editor/tests.rs).

## Build the layered bass

1. Open the devices of an empty track. Choose *Instrument*, then
   *Bass*. In *Racks* group Bass and add an instrument chain.
   Choose *Sampler* and open *Devices in this chain*.
2. In *Controls* choose *Find sound*. Choose a WAV file, then
   *On keys*. Set *From* and *To* in whole frames of the original
   recording. *To* is the first frame left out. Put a short attack
   over the bass. Check the sound on its own with *Audition sample*.
3. Apply it. Move *Root key* to the key the recording should match.
   Leave *Gate* on for a sound that should stop with the bass.
   For a hit that should finish even on the shortest note, turn
   on *One shot*. Play the track.
4. Close the controls and go back to the rack. Save the rack,
   start another song and load it from the Project menu.

**Tested through the [window](../../crates/desktop/tests/window/racks/presets.rs).**
Use opposite levels on the recording's two channels. The bass
has equal levels, so their difference picks out the attack. Check
2,400 frames of attack and the continuing bass. Save just that
interval. Delete the original before loading the rack. Remove
the rack file and play the same key. All 9,600 stereo frames
agree in rehearsal. The [editor tests](../../crates/desktop/tests/window/sounds/sampler.rs)
cover a keyboard, pointer, accessibility actions, cancellation
and the last frame of a long recording.

**Unknown.** How it feels to play on a physical keyboard, what the
layers sound like to a player and how the editor reads in VoiceOver.
