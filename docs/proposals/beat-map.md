# Recordings that follow the beat

**Reviewed 27 December 2026.** The [timing contract](../timing.md#beat-anchors)
now has the rule, examples, error bound and tests. The [song contract](contracts.md#4-sounds)
shows the fields. The [architecture review](../reviews/2026-12-26h.md#before-a-recording-follows-the-beat)
found the original problem with cuts.

## What changed in review

- A cut used to point at a frame even when it followed a beat. Moving the
  shared anchor from 48,000 to 50,000 left the second cut 2,000 frames behind.
  Keep both ends in beats. A missing end means the inverse at the end of the
  recording. Extrapolate the nearest line in both directions. Reject a flat
  line, a backwards one, or a reading outside the file.
- The owner chose shared anchors with **Make independent** for an exception,
  and mirrored beats on reverse. A beat names a boundary. The sample on
  its earlier side comes first going backwards. This resolves the one-frame
  ambiguity in the draft's example of a hit on beat 3.
- Compare the recording beat at a join. Two cuts can be continuous even if
  their windows and ages differ. Their filters must see the same neighbours.
  A crossfade can have just one side following the beat. Correcting both
  frame ages on Capture would move it, so consider the two clocks separately.
- At 174 BPM a break of 85 BPM needs a step of 174/85, already above two.
  Keep eight as the ceiling including rate conversion. The existing filter
  has bands up to that speed. They need preparing before a callback.
- A straight approximation of a ramp misses by 0.021 frames in the
  [review's example](../reviews/2026-12-26h.md#before-a-recording-follows-the-beat).
  Keep the square term. The draft's signed 64-bit bend at 2⁻⁶⁴ cannot
  describe a bend of half a frame. Use 2⁻⁵⁹ and include the initial
  beat in the error budget. Enter a piece by its frame count when seeking.
- A disk request needs the actual place on the curve, with room for the
  filter. [Preparing the start of a launch](long-sounds.md#how-it-goes)
  now uses the very same cue, even in the middle of a long sound.

Pitch follows speed until the player chooses [Keep pitch](stretch.md).
Finding beats automatically is separate work.

## As built

A whole recording starts with the length of its clip. For part of one,
suggest two points at the song's starting speed. Convert existing ends
to beats on that first line before applying the player's changes. Otherwise
the very first anchor edit would leave the cut where it was. An edit
checks every cut it would move, even in a clip that isn't selected.
For recordings made on one clock, select their clips and choose **Link
selected**. The files must have the same rate, length and first moment. The
program can compare the first frames of files from a single Capture.
Only the player knows which microphones shared a clock.

[Take lanes](comping.md) already knows which microphones the
player linked. Edit one and all the corresponding cuts follow,
including the outgoing side of a crossfade. Begin with a straight
line up to the end of the shortest file. Suggest extra anchors
on the exact boundaries of the passes. A recording can have several
passes in one file. Checking the end of the file alone would let
a phrase run into the next pass.

A loop test found that a crossfade at a return can land on the right
beat at the wrong level. The [two origins](../timing.md#beat-anchors)
keep the age of the fade separate from the place in the recording.
Only a mapped reading can need the extra field. A damaged reading is
[kept out of play as a whole](../../crates/project/tests/anchors.rs).

## Cost on one Mac

**Measured** with the [long example](../../crates/studio/examples/long.rs)
in release mode. Give it a 20-minute stereo file, a duration in seconds
and `--anchors`. Sixteen tracks play the recording from different places
at 174/85 speed. The rehearsal jumps every two seconds. It checks for
both late file frames and silent blocks. At 48 kHz a block of 256 frames
has 5.33 ms.

With a 48 kHz noise file, none of 4,491 blocks in 24 seconds were silent
and no frames were missing. Still, 25 ordinary blocks ran over time,
one by enough to take 20.99 ms. The 99th percentile was 4.66 ms.
Two repeats measured thread processor time too. In 24 and 48 seconds
the longest ordinary blocks took 4.38 and 4.30 ms of elapsed time.
Processor time at the 99th percentile was 1.32 and 1.30 ms. No frames
were missing in either run. **Unknown** why the first run was slower.
These runs used no fades, sound card or installed plugins. They tell
us neither the safe track count nor how a real break sounds.
