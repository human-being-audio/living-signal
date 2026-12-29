# Keep pitch

**Built 27 December 2026.** The [timing contract](../timing.md#keeping-the-pitch)
defines the sound. [Three breaks](../GOALS.md#order-of-work) still need
a player to listen. No new library, background service or file alongside
the recording is required.

## Play it

Put the first hit on a beat in [Beat anchors](beat-map.md). Press P
on the waveform. Leave Tune at zero to hear the original pitch or
type a change in cents. Return to the waveform and press Return again
to apply. The song keeps playing while the editor reads the original.
Escape abandons the draft.

For two microphones on the same clock, choose clips with matching
first frames, lengths and sample rates. Choose **Link selected**.
A later change of tuning or an anchor moves both. **Make independent**
keeps the current choices and gives the copy a clock of its own.
Changing pitch on one copy then leaves the other alone.

## Why the first sample matters

A hit in the second microphone can be weaker, or seven frames later.
Two searches might pick two different places to repeat. Combining
the microphones first can cancel the very sound that matters.
[The review](../reviews/2026-12-27.md#before-keeping-the-pitch)
asked for one decision from separate channels, an exact start through
a return and a versioned result a second computer can play.

**Measured.** One candidate kept a 375 Hz tone within 0.01 Hz.
On isolated clicks its second hit at 174 BPM landed on frame 16,064.
The song needed 16,552. At 90 BPM there were extra hits. Even at
original speed the four-second tone came back five frames short.
This was FFmpeg 9.0.2 on one Mac, using the `atempo` filter at
1.45, 0.75 and 1 on 192,000 stereo float frames at 48 kHz. For the
tone, use opposite polarities of a triangle repeating every 128
frames. For clicks, set the left channel to one every 24,000 frames
from zero and the right seven frames later, with silence in between.
Repeatability on that computer did not settle the placement of a hit.

## What the song keeps

[The worker](../../crates/studio/src/studio/pitch.rs) reads verified
originals. It has room for one running search and the most recent
request. Cancelling drops the result even if a disk read is still
finishing. An edited selection or a change of file cannot apply
a search for the previous group.

[Find the attacks](../../crates/sound/src/periods.rs) in each direction.
Merge them in listening order across up to 32 recordings. Keep the
first of close hits within four milliseconds. Include frame zero.
After the protected start of each interval, compare a window up to
20 ms long at different distances. Take up to 64 samples, staggered
within evenly spaced bins. Try distances from about 8 to 28 ms,
shorter when the interval or the 4,096-frame limit requires it.

Quantize each channel separately to signed 16 bits with 8,192 units
per one. Add squared differences across channels and microphones,
then divide by total energy, with a denominator of at least one.
Compare ratios by integer multiplication. Break ties by proximity
to 13 ms, then by shorter distance. Bound the search at 2³⁰ stereo
comparisons across both directions and 65,536 intervals per direction.
No search takes place in the audio callback.

The map stores [the results](contracts.md#4-sounds), method
`periods` version 1 and tuning in cents. The file's first frame,
for microphones from one Capture, is the frame returned by the tape
writer. Compare starts within that Capture even if the tracks had
different offsets. The player still identifies the common clock.

The two readings of a grain advance at the chosen pitch. Their
relative levels follow the beat. At the next attack begin again.
On a loop return a previous beat might have taken a different time
to play. Capture keeps the heard age of the current grain, separately
from any fade. The [example](../../crates/project/tests/songs/4-stretch.json)
shows both sides of a join.

## Cost on one Mac

**Measured** in release mode on Apple silicon. Use a 20-minute
48 kHz stereo file and these [rehearsals](../../crates/studio/examples/long.rs).
They play 16 places in the same file at 174/85 speed. They jump
ten times and count silent blocks and file frames that missed their
deadline. No sound goes to a device.

```sh
cargo run --release -p studio --example long -- FILE 20 --anchors
cargo run --release -p studio --example long -- FILE 20 --pitch
cargo run --release -p studio --example long -- FILE 20 --pitch=73
```

The file was generated noise. It gave just one interval each way.
The two searches took 2.18 and 1.89 ms after loading. A recording
with many attacks will cost more. A separate measurement around
the same 256-frame rehearsal call used the thread's processor clock.
A second thread did unrelated arithmetic at the same interval.
Each block had 5.33 ms. Exclude jumps from the ordinary block times.

| Reading | Blocks including jumps | 99th percentile, elapsed | 99th percentile, processor | Late by elapsed time | Slowest jump |
| --- | ---: | ---: | ---: | ---: | ---: |
| Pitch follows speed | 3,738 | 3.87 ms | 1.43 ms | 12 | 16.49 ms |
| Keep pitch | 3,742 | 1.81 ms | 0.79 ms | 1 | 8.81 ms |
| Keep pitch, +73 cents | 3,743 | 4.08 ms | 1.90 ms | 23 | 4.58 ms |

Zero silent blocks and zero missed file frames in all three runs.
No ordinary block used more than 2.80 ms of processor time.
At +73 cents the slowest ordinary block took 10.76 ms with 1.87 ms
on the processor. The independent thread missed 48 deadlines in
that run. These figures include scheduling delays on a busy machine.
At zero cents and equal sample rates a grain can read whole samples.
The other two settings use filters. Nothing here qualifies a real
interface at this buffer size.

## Checks

- **Bounded-checked.** [65,664 combinations](../../crates/timing/tests/grains.rs)
  of small intervals, ages, directions, lags and positions kept both
  readings inside the interval and protected the start. Separately
  tested both directions of 65,536 intervals on 2³² frames. One
  more interval was refused. A 24 kHz one-frame interval incorrectly
  played twice at 48 kHz when both clocks agreed. The ordinary
  aligned path now leaves that interval to the grain clock.
- **Tested.** [Automatic analysis](../../crates/sound/tests/periods.rs)
  chose five periods of the triangle. [The engines](../../crates/headless/tests/sounds/anchors/stretch.rs)
  reproduced the untuned samples, kept the delay between clicks,
  and cancelled two opposite recordings through a ramp. At seven
  tunings between the octaves a second of upward zero crossings
  measured within 0.02 Hz at 174 BPM forwards and 90 backwards.
  Solo and mute gave the corresponding stem. Check a live edit,
  seek, split, reversal, missing neighbour and captured return with
  and without a crossfade.
- **Tested.** [A launch after playback begins](../../crates/headless/tests/sounds/starts.rs)
  needs the actual pages before any disk work. Removing preparation
  lost 1,409 frames. A startup test alone missed this because the
  handover could read the page before audio began. A separate
  [allocation counter](../../crates/headless/tests/realtime/long.rs)
  stayed still through a crossfade between two pitched disk files.
- **Tested.** [Reopen and export](../../crates/studio/tests/sounds/anchors.rs)
  kept seven frames between two microphones wherever both had a hit.
  The mix and each stem were checked against samples placed by hand.
  A [frozen render](../../crates/headless/tests/frozen/stretch.rs)
  checks every sample of a tuned join at 44.1, 48 and 96 kHz.
  [Window tests](../../crates/desktop/tests/window/sounds/anchors.rs)
  cover keys, pointer, accessibility actions, cancellation and Undo.
- **Unknown.** How it sounds on the player's breaks, sustained chords,
  changing pitches, reverberant tails and wide tempo changes.
  A short comparison after one detected attack cannot track every
  change that follows it. A missed or misplaced attack can smear or
  repeat. Check three real breaks against the original, including
  the bass, the space between microphones and the end of a bar.
  A physical screen reader and real hardware still need checks.
