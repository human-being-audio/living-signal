# Borrow the groove of a bar

Select the notes that have the feel you want. Choose **Copy groove**
in **Notes**. The source grid decides which steps to listen to.
Select notes in one or more clips, then choose **Apply groove**.
Preview the timing and, if you want, the accents. The original notes
keep playing until you press Apply. Escape or Cancel leaves them alone.

This is an edit to the notes. The song keeps their new times and
velocities. It needs neither the source clip nor a running effect.
Undo takes back the whole change. The groove belongs to this window.
It can be used again even after a copy of notes or clips. Nothing
goes on the system clipboard.

## Read a groove

The **Groove** button beside Close notes shows the step you copied.
It stays in reach when the other tools scroll. Choose it to apply
the same pattern again. The last amounts you applied belong to this
copy. Copying another groove starts over. Opening a song clears it.

In the preview each short tick is a straight step. A peak to the
left is early, one to the right is late. Height is velocity. Press
a peak or use Shift-Tab from Timing and step through the played
accents with the arrows. Home and End go to the first and last.
The triangle marks the step you are reading. The numbers below it
give its place, its offset as a share of the step, and its velocity.
The reader also gets the exact fraction of a quarter. On a crowded
grid several attacks can share a column. The highest peak is drawn.
The keys and the reader can still reach them all.

Tab between Timing and Velocity. Type a whole percentage, use the
arrows or pull from the current amount. Shift gives finer movement.
A single click sets the amount there. A double-click resets it.
Return from either control applies the preview. The message counts
each changed note once, even when both its start and velocity change.

## What comes across

The pattern lasts one written bar of the source, starting at the
beginning of clip time. It repeats at that length on the target.
Choose a step that divides the whole bar. Triplets work. Auto means
sixteenths. Free affects the pointer only. Copying freezes the step
as well as the pattern.

1. Find the nearest straight step to each selected start. A tie goes
   to the later step. Keep the signed distance from that line as an
   exact fraction of a quarter. A note just before the next bar can
   be early for step one.
2. Count a chord at the same time once, even across clips. Its accent
   is its strongest note. With several attacks at a step, use the
   median offset and the median accent separately. Take the lower
   middle value for an even count. An empty step has no effect.
3. Match each target start to its nearest source step. Pull towards
   that line plus the offset. Timing starts at 100%. At 50% go
   halfway there. At 0% leave the start alone.
4. Velocity starts at 0%. At 100% bring the strongest note of each
   target chord towards the copied accent. Move the whole chord by
   that amount in the original 16-bit units. Round a half step away
   from zero. Stop at the first limit so the differences survive.
   An imported strike below 512 keeps its value when asked to go
   softer. It can still move up with the chord.

Use the [same room as Quantize](piano-roll.md#bring-starts-towards-the-grid).
Keep the length of every note and leave other notes and the clip ends
alone. Simultaneous starts move together. Keep release, tuning, note
order and unknown fields. If a source changed under the selection,
or the arithmetic cannot represent the result, refuse the whole edit.

## A late sixteenth

At 120 BPM and 48 kHz the second sixteenth starts on frame 6,000.
Copy a note 100 frames late and apply it to a straight sixteenth.
Half timing gives frame 6,050. Full timing gives frame 6,100.
In the next bar the same step moves to 102,100. If a note hits a
fixed neighbour first, the whole chord stops there.

A [playback experiment](../reviews/2026-12-26g.md#stress-the-next-decisions)
lost attacks by choosing each block's notes before changing their
times. Editing the exact starts lets playback, seeks and Capture
use the existing schedule.

## Evidence

**Bounded check.** The [edit tests](../../crates/project/tests/groove.rs)
compare 21,816 combinations with integer arithmetic in ticks. There
are six copied offsets, three bars, twelve start positions and every
whole percentage from 0 to 100. Other tests cover triplets, a 7/8
pattern, selected neighbours, soft strikes and a bar with four billion
possible steps but one occupied step. Storage depends on played notes.

**Tested.** [At 48 kHz](../../crates/headless/tests/touch/groove.rs)
play a one-quarter clip four times. Copy an attack 50 frames early,
double the peak velocity and remove the source. Overdub a note by
hand. Compare 96,000 stereo frames with an independent kick formula.
The first frame of each strike, the tails and the silence agree to
the bit. This covers live playback, Capture, reopening with each
engine, the mix and its stem. Repeat with buffers of 32, 64, 128,
256, 512 and 1,024 frames. The live key waits for the buffer and 2 ms.
The take has that key at the beat the player heard. The copied
attacks keep their own times throughout. The sound card is simulated.

**Tested in the window.** [Mouse, keys and reader actions](../../crates/desktop/tests/window/groove.rs)
cover two clips while playing, getting the values by name, a
cancelled pull, a typed percentage, Undo and Redo. They check the
first bar and the controls together at 840 by 320. An incompatible
triplet in 7/8 leaves the previous groove available. Reopening even
the same file [clears that copy](../../crates/desktop/tests/window/sounds.rs).
During the tests Backspace with Cancel focused used to delete notes
behind the preview. It now leaves them alone in both previews. A
physical screen reader is untested.
