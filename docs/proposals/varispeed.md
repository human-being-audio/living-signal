# Speed in Edit sound

Play a cut at half speed for a sound one octave lower. Double its
speed for an octave up. Keep the same start, turn length, following
cuts and notes. A longer reading can be cut short. A shorter one
leaves silence. Loop, Slip and Crop still set the music's boundaries.

Use **Clips → Edit sound** or **Edit sound** above the notes.
Choose half, original or double speed. Type a percent with up to
three decimal places, or a ratio such as `2/3`. The field keeps
the ratio where a percent would lose precision. Changing speed
also changes pitch. Following the beat or keeping pitch constant
will need a different rule.

**Apply** changes speed, direction and fades in one undo step.
The preview shows the whole edited sound. The clip can end before
the preview does. **All cuts** affects only the controls you touch.
Turn it off to choose one cut. Remove a crossfade before changing
the settings of its cuts. Each side can already have its own
speed when the join is made.

Keep the song as it was until every requested file is ready.
A missing original can prevent a speed change even while the
converted sound plays. At original speed the song can still use
that converted sound. Save or Play tries unavailable files again.

## The source

Use a speed from 1/2 through 2. Store the reduced fraction in the
[reading](contracts.md#a-reading-as-built), for example `"speed": "3/2"`.
The two positive integers each fit in 32 bits. Either side of a
[crossfade](crossfades.md) can have its own. Leave off the field at
speed one, and use the existing conversion with the same samples.

Keep the [edit times](sound-edits.md#the-window-on-the-file).
When speed changes, round the two absolute boundaries to original
file frames, once each, ties up. Without `to` it ends at the end of
the file. Refuse an empty interval. Play those samples at the
[exact step](../timing.md#playing-a-sound-at-another-speed).
Keep the physical interval, speed and direction in the
identity of a reading. A 96 kHz file can have two different
selections [11, 2013) and [12, 2014) with identical 48 kHz
boundaries [6, 1007). Half speed must distinguish them.

Fades are still measured in the time that they are heard. A speed
change keeps those lengths. Refuse the edit as a whole if the
fades no longer fit. At another output rate each fade is as long as
it says, to the nearest frame, ties up. That is the same rule as at
ordinary speed. A one-frame result stays silent.
A crop or a split advances age without restarting a fade or moving
the edge at which the filter sees silence.

### Start part way through the reading

An incoming sound may be slipped before a join. Keep its entire
physical interval. Store in `advance` how many seconds of it are
over at the join. Every output rate rounds that to its nearest
output frame, ties up. An ordinary split keeps the window intact.
See the [fractional join](../timing.md#playing-a-sound-at-another-speed).

## Filter

In a 96 kHz original a 32 kHz tone belongs at 16 kHz after
slowing by half. An ordinary 48 kHz copy has already lost it.
Read the original samples in one pass, including at a fractional
final position. A step of one original sample is a direct copy.

Otherwise use a windowed sinc. Round the greater of one and the
step up to width B. There are 32 equal intervals per octave,
through B = 256. Only the filter width is rounded. The cutoff
is 0.465 / B cycles per original frame. Use radius 65 B and a
Kaiser window with beta 14, subtracting its end value before
normalizing. Fit a quadratic through three Chebyshev nodes per
phase cell. Fold the second half of the cells by symmetry.
Accumulate strips of up to 384 taps in eight stereo sums. Combine
long strips at double precision.

Each of 257 fixed widths has at most one resident table in the
process. They hold coefficients alone. Prepare on demand outside
playback. In a race the first complete table stays. A failed
allocation can be retried. The [storage check](../../crates/sound/src/rate/varispeed/kernel.rs)
counts 47,906,712 coefficient bytes if all are used. One output
frame reads at most 33,282 original frames, far fewer at ordinary
music rates. The step fixes the position even when a different
project prepared the same table first.

## Preparing a recording

A file worker checks the actual bytes, name, digest and shape.
An edit can ask for that work. It cannot allocate a recording
or cause file access during playback. At the same rate, keep
one shared sound. At different rates, budget the additional
originals and their overview and attack indexes together.
Allow up to 1 GiB and 256 additional originals. Include those
still held for an engine change, a recovery or an export. These
limits do not bound the memory of the entire program.

Prepare each interval against the actual file length. Require
finite PCM with magnitude no greater than one sixteenth of the
largest finite sample value. Check every row of stored coefficients
for a bound of four on the sum of absolute weights, including
both correction terms. A new speed cannot substitute a different
rate or a reading outside these limits. Keep the old take if a
change cannot be made.

## Evidence

Run `cargo test -p sound` for placement, hard bounds and direction.
Run `cargo run --release -p sound --example speed_sweep` for
interior tones at ordinary and unusual rates, through the transition
and on both sides of the width boundaries. Each test signal is a
sine and cosine at the same frequency. Compare both outputs to
their analytic phases or to zero where folding must be suppressed.
No microphone or audio output is needed.

**Measured on Apple silicon.** The release sweep checked 8,581
pass readings through 5/12 of the lower rate and 7,699 stop
readings from its Nyquist frequency. The worst RMS errors relative
to the test signal were −128.951 and −129.720 dB respectively.
The largest absolute sample error in either set was below
0.00000056. These are the tested tones and phases. The filter
has a transition band. This does not establish the same rejection
for every signal, phase or rate.

**Tested.** The [half-speed check](../../crates/sound/tests/varispeed.rs)
plays a 32 kHz tone at 16 kHz, reading in either direction after
the original handle has been dropped. One thousand speeds from
96 to 48 kHz share 64 tables. The [block check](../../crates/sound/src/rate/varispeed/cases.rs)
gave identical sample bytes on native Apple silicon and WebAssembly.

**Tested with songs.** Both engines, mix and stems distinguished
the two physical windows above. One saved 96 kHz frame after a slip
rounded away at 48 kHz. Both engines and exports kept the following
clip intact. The [join check](../../crates/headless/tests/sounds/speed.rs)
compares each side to a known signal. It also covers a launch
removed from the Launcher during a take, Capture and reopening.
The [studio check](../../crates/studio/tests/sounds/speed.rs)
saved the original, removed the import, reopened and exported it.
The [heap check](../../crates/headless/tests/realtime/speed.rs)
changed direction and ratio while running at six block sizes from
32 to 1,024. It saw no allocation or free on the playback thread.
The [window tests](../../crates/desktop/tests/window/sounds/speed.rs)
cover keys, pulls, cancellation, accessibility actions, mixed cuts
and an original that disappears. These tests use silent hosts.

## The cost of a join

The two sides of a crossfade can both need a filter. Read each
side in blocks. Keep the same order when adding fading voices.
Apply the incoming envelope once, when combining the two sides.
If the original is missing, the converted side can still play.

At most four changed readings per reel keep a
[short start](../../crates/headless/src/reel/original.rs), in
table order. Skip files above four times the output rate.
Prepare up to 64 stereo frames off the audio thread. On a seek,
start again at the new position. Keep up to 256 frames, filling
the rest only from samples already needed for playback. Save
raw frames so each voice can apply its own gain. Other readings
use the same filter without saving its output.

**Measured on an M2 Pro.** Each saved start took 2,064 bytes.
That is at most 516 KiB for 64 reels, plus eight bytes per
changed reading and allocator overhead. A second rig has its
own storage. A warm 96 kHz build went from 1.37 to 2.63 ms.

Run `cargo run --release -p headless --example seams -- 20`.
The [example](../../crates/headless/examples/seams.rs) uses
64 synthetic stereo tracks at 48 kHz output. It times the live
player and the scheduler separately. Each run measures 20,480
frames after 4,096 frames of playback. These are medians of
three run medians in ms for playback at a repeated join. The
two numbers in each cell are for 64 and 256 frames. The last
column counts 64-frame calls over 1.33 ms before and after.

| Source | Single frames | Blocks and saved starts | Over budget |
|---|---:|---:|---:|
| 48 kHz | 0.752 / 1.697 | 0.377 / 0.509 | 0 to 0 of 120 |
| 96 kHz | 1.188 / 2.798 | 0.595 / 0.728 | 8 to 0 of 120 |
| 192 kHz | 2.158 / 5.143 | 1.048 / 1.191 | 120 to 1 of 120 |
| 192 kHz near double speed | 3.150 / 7.552 | 1.525 / 1.701 | 120 to 120 of 120 |

The first visit costs more. In 15 fresh players the first
256-frame join at 96 kHz took 2.24 ms at the median. The next
took 0.75 ms. Near double speed at 192 kHz the first took
6.07 ms, over the 5.33 ms budget. With a 298-frame overlap at
192 kHz, even warm runs missed 27 of 240 times. These are
software measurements. Hardware dropout rates remain unknown.

**Tested.** A comparison against the previous player matched
1,842,004 stereo frames bit for bit in 20,000 commands. A
separate allocator check saw no allocation or free in 2,880
playback calls. The [sample tests](../../crates/headless/src/reel/tests/speed.rs)
use known values for each side, including an interrupted join
with four voices fading away.
