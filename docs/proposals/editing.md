# Editing a phrase

A phrase can cross tracks. A drum pattern on one track and a WAV on
another should stay together while the musician moves them, even while
the song is playing. The note editor and the Arrangement share a time
grid. A selection belongs to one of them at a time.

## Try it

1. Open the Arrangement. Drop a WAV beside a clip that plays notes.
2. Pull a box from empty space across both tracks. Shift adds to the box.
   Shift-click one clip to leave it out or put it back.
3. Open Grid and choose 1/8 triplet. Press Right three times. Both clips
   have moved exactly one quarter note. Their starting offsets still differ
   by the same amount.
4. Pull either clip by its middle. Cross an open automation lane. It takes
   up room but only the tracks count. At a song edge the whole group stops.
5. Duplicate with Command-D, delete the copies, then undo twice and redo
   once. The copies should be selected again. On Windows and Linux use Ctrl
   for Command.
6. Open a clip with notes. Shift-drag from empty space to select a chord.
   A plain drag there draws a note. Move the chord by a triplet. Undo
   should bring the chord and its selection back.
7. Select clips on several tracks and press Return to [edit their
   notes together](piano-roll.md) in clip time.

## Changing a source length

Growing a clip leaves its original notes alone. Shortening it removes
starts outside the new length and cuts long notes at the end. Check that
the song reader can still add each new length to its start. Wrap each
placement's own offset into the new cycle. Recount turns of a split
that still joins, as in [note chance](../timing.md#note-chance).
Work out every change first.
If any offset or note end cannot be stored exactly, leave the whole edit
alone. Capture also refuses an old offset it cannot wrap into a new length.

Two beats can share a denominator too large to square. To count a/b
and c/d in the same units, divide b and d by their greatest common factor g.
The counts are a × (d/g) and c × (b/g) in units of g/(b × d). Use the
remainder for an offset. During playback, try this common unit if direct
arithmetic overflows. Keep the existing tests for stored ends and for
joining two placements. Those checks affect how an old song sounds.

Tested with a note at 1/(2⁶⁵ + 1), different offsets on two tracks, repeated sounds
and all six buffer requests at 48 kHz. A bounded check compared 10,395
positions with a count of whole turns and a known remainder.
The full range of signed 128-bit fractions is not guaranteed.

## Split, trim, slip and loop

Select the clips, press the ruler and open **Clips**. The small line with
a cap at either end is where the selected clips will split. The playhead
continues even while the start mark moves. The mark follows bars on Auto,
or the chosen grid. Hold Alt for a free position.

| Action | Key | What stays put |
| --- | --- | --- |
| Split at start | Command-E | Every note, sound and unselected placement |
| Trim start | Alt-Shift-Left or Right | The right edge and the music between the edges |
| Slip | Alt-Left or Right | Both edges. The contents move left or right inside them. |
| Loop selection | Command-L | The clips. The loop covers the selection, including gaps. |

To cut between grid lines, [find a transient](transients.md) in a selected
sound. You can use the same frame to split or trim several tracks at once.

Use Ctrl for Command on Windows and Linux. Drag the left edge to trim,
the right edge to change the end, or the middle with Command held to slip.
Moving the contents left plays a later part of the source at the same beat.
It wraps at the length of the clip. The preview and the committed edit use
the same fractions. A selection moves by one amount. Trim stops at zero,
at another selected piece or when the shortest has one step left. A clip
already shorter than that keeps its length when trimming to the right.

Split leaves the parts linked to the original clip. They can move, slip
and trim separately. Editing their shared notes or sounds changes the
source in both. The left piece keeps its id. The right gets a new id and
`"continues": true`.

Two pieces play as one when the second has that mark, touches the first,
uses the same clip and starts at the exact next offset around the clip.
The rule also works after a move beside a different copy at the same
phase. A gap, an overlap or a different offset is never a join. A pair
without a mark still begins twice. The song on disk keeps the editable
pieces. The player can hear one continuous note across any number of them.

On a track with a whole bar free at the start mark, **+** adds a new clip
there and opens it. The name includes the track and the exact position.
Tab to the button and press Return, or use the screen reader action.

## Editing just one copy

Copy, Duplicate and Split keep a link to the original. The chain beside a
clip name counts every place that edits the same notes and sounds. It
includes Launcher slots, even when the Launcher is out of view. A repeat
inside a placement still counts as one place.

Select the copies to change. Choose **Clips → Make independent** or press
Command-Shift-D. Each occurrence now has its own notes and sound cuts.
The new clip keeps the name, the whole cycle and any fields this version
does not know. Only the source id changes. The WAV stays where it is and
no samples are copied. Clips that are already independent stay as they
are. One undo restores the links and the selection.

Selected pieces that play as one stay together. Selecting a single
piece works too unless it would break a held note. Then the whole edit
waits until the musician selects both sides. The same work limit as for
a new scene covers all copies together, including checks for held notes.

Tested with all 255 nonempty selections of eight half-beats, a note
from beat one to beat three counting from zero, and one continuous
sound. Another test separates the middle of an unwarped sound while
playing through a change from 120 to 60 BPM. The first 120,000 stereo
frames match the input bit for bit through the edit, in both engines
after reopening, and in the exported mix and stem.

## Crop to selection

Use this after trimming a take or repeating a short pattern. Select its
placements and choose **Clips → Crop to selection**, or press
Command-Shift-J. Each selected phrase becomes an independent clip.
The first beat that plays becomes its start. Extend the placement later
to repeat the new cycle. **Trim start** alone keeps the old cycle.

Select every joined piece of a split phrase. The new clip keeps those
splits and any notes held through them. A fresh attack at a boundary
stays a separate attack. A crop can cover several tracks. Each phrase
keeps its own start and end. One undo restores the original links,
offsets and selection. A repeated note with [chance](../timing.md#note-chance)
keeps its draw even though it now has its own place in the new
cycle. Each repeat of a chord can now be edited separately.

Keep the original file frame and the exact amount of music skipped in
each cut. The playback rate, direction and fades still refer to the
same part of the recording, even across a tempo change. The original
clip and other placements, including Launcher slots, do not change.
**The WAV still contains the entire recording.** Export the part you
want to share if the rest must stay private.

A cycle must last at least a 256th note. Refuse the whole request if
a fraction cannot be represented or if the copies together exceed the
same 262,144 units of work as a scene. A single independent cycle that
already fits stays as it is.

Bounded-checked all 1,152 combinations of 24 starting positions and
48 lengths at sixth-quarter intervals, split at each step. Tested a loop
through a reversed fade and a tempo change. A five-split example checks
264,000 stereo frames against independent sample values in both engines,
before and after reopening, and in mix and stem exports. The live
handover matches the unedited performance including the signs of zeros
at the mix bus. Tested keyboard, menu and accessibility actions in a
simulated window.

## Zoom about a point

Pinch or use Ctrl and the wheel in either editor. The fixed header on
the left stays put. The same musical instant remains under the pointer
while there is room to scroll. Vertical scrolling stays where it was.
The scale changes continuously between 1 and 4,096 points per quarter
on the Arrangement, and between 8 and 4,096 in a clip. Buttons double
or halve it. The clip's waveform, notes, playhead and velocity pins use
the same scale. A drag in progress keeps the scale it began with.

**Tested** with Rune pinch and wheel events, including at a nonzero
scroll position and during simulated playback. Physical trackpad feel
and input to paint latency are still unknown.

## Take a phrase to another place

Use **Copy clips** with Command-C, or **Cut clips** with Command-X.
Press the ruler, then **Paste at start** with Command-V. A phrase keeps
its tracks, offsets, exact spaces and held notes across splits. The new
placements share their clips with the old ones. A paste can cover other
clips. Undo brings the whole track layout back.

The clipboard stays in this window. It remembers the track and clip by
identity. Reordering tracks cannot move a paste to another instrument.
If a track or clip has gone, nothing is pasted. Restore it and try again.
The clipboard keeps the links even after a cut. Copying makes no undo step.
[Copying notes](piano-roll.md) replaces those links. Saving leaves the
clipboard alone. Opening or recovering a song clears it, even on reopening
the same file.

## Automation follows clips

Select part of the Arrangement. Open **Clips** and turn on **Automation
follows clips**. A line between two points appears beside Clips. Each
open lane with points shows brackets under the selected clips. Hidden
lanes follow too. This choice lasts until another song opens. It starts
off, costs no undo step and stays out of the file.

- Move or duplicate the selection along its tracks. The part of each
  control lane under a selected clip goes with it. Gaps stay put.
  The new clips and automation win where they cover the old ones.
- Copy remembers what the lanes said then. Cut also removes those
  intervals. Leave the switch on to paste them at Start. Turn it off to
  paste only the clips. Turning it on after copying just the clips does
  not invent lane data.
- Cut, delete and move hold the value coming into the space left behind.
  The old lane resumes at its far edge. A clip owns the points at its
  start. Those at its end belong to what comes next.
- The lanes belong to the track. Split, trim, resize, slip, crop and
  transfers to and from the Launcher leave them alone. The tempo and
  master stay put.

Try a line that rises from 0 to 1 over four quarters and drops to 0.
Move quarters 1 through 3 to beat 5. It now holds 0.25 from 1 to 3,
jumps to 0.75 and finishes its rise. The copy at 5 starts at 0.25.
It reaches 0.75 at 7, where the setting jumps back to 0. This works
even though there were no points inside the clip.

If a track has written automation, turn the switch off to move its
clips to a different track. A matching name says nothing about the
setting it would turn. A paste checks the identities of the track,
clip, control, device and setting. If a plugin would need a reset
before its first point, only the plugin knows that value. Leave the
whole selection alone and say why.

The clipboard can keep 262,144 placements and points in all. Writing
has a separate limit of 262,144 across all lanes. Count each existing
point, interval in each lane, new endpoint, copied point and the work
of copying its extra fields. Only real points bring extra fields.
Generated edges get none. All this happens away from the audio thread.

**Bounded-checked** across 2,992 moves and copies on one lane, with
104,720 positions compared to independent integer formulae in the
[interval tests](../../crates/project/src/lane/interval/tests.rs).
[Project tests](../../crates/project/tests/follow.rs) exercise both
kinds of clip, stale identities, clipboard fields, the work limit and
reopening. [Window tests](../../crates/desktop/tests/window/follow.rs)
cover the choice, drag, resize, keyboard, Undo and Redo.

**Tested** at 48 kHz and 120 BPM with a [simulated plugin](../../crates/headless/tests/remote/jumps.rs).
Moving the part from 1 to 2½ to beat 5 sends 0.25 at frame 120,000,
0.5 at 144,000 and 0 at 156,000. That last beat falls between the
64-frame updates. The change takes effect there. The live test uses
32, 128, 256 and 1,024 frames per call. It captures, reopens and
checks the same frames on export. Splitting a line can change rounding
or send a new endpoint between ticks. Identical audio from two
different sets of points is not guaranteed.

## Between the Launcher and Arrangement

- In the Launcher press **Edit**. Each clip and each scene with clips has
  an arrow to the start mark. Press a clip's arrow for one turn. Press a
  scene's arrow for one turn of its longest clip. Shorter clips repeat.
  Empty slots, Stop and Back to Arrangement leave those tracks alone.
  The Arrangement opens with the new placements selected.
- On the Arrangement select any number of clips and choose **New scene
  from clips** or press Command-Shift-C. The Launcher opens in Edit at the
  new scene. Its name has the focus. Undo before leaving the Launcher
  brings the selection back. Either direction takes one undo step.
  Neither action launches a clip or changes which track is on stage.

The new scene starts where the first selection starts and loops at the
end of the last. It keeps rests before, between and after the music on
each track. A single complete turn, even one split into pieces that still
join, keeps the original clip. Other tracks get new clips with their
own notes and cuts. Each cut still points at the same file. Its starting
frame stays in that file's sample rate. A slip stays in musical time.
An edit to the new notes leaves the original notes alone. Matching copies
can share one new clip. Unselected tracks have empty slots. Track
automation stays on the track.

The new clips use the same song format. The cost of writing out a long
repeat is bounded to 262,144 units of work for turns, events and extra
fields. A phrase that would take too much work, or whose
beats cannot be represented exactly, leaves the song untouched.

## What the grid means

Auto follows the zoom on the Arrangement. Its steps go from a bar to the
beat of the time signature to a sixteenth. The loop takes at least a beat
per step on Auto and always lasts at least one quarter note. New empty
clips begin on bars on Auto. The note editor uses sixteenths on Auto.

Choose a fixed division to share it. Beat is an eighth note in 7/8.
A quarter note stays a quarter note. An eighth-note triplet is one third
of a quarter note. A clip uses the first meter of the song. Its bars
start at its own beginning. A new item starts on the line at or before
the pointer. Automation points use the nearest line. An item that is
already there moves in **relative** steps. A player who put a note a
little late keeps that feel.

Use Alt on a drag for a single unsnapped gesture. Command-4 switches
pointer snapping off or on. Free movements are measured in 4096ths of
a quarter note. Arrows still use the chosen step. The screen determines
which step the musician meant. The song stores musical time as a fraction.
The active division and selection stay in the window and never enter a
song file. The launch grid and the transport clock stay as they were.

## What stays together

A placement names a clip. It has a start, length and offset. It can play
notes, sounds or both. Moving or repeating it leaves the source alone.
Copies play the same clip. Editing its notes changes every place it plays.
Shortening a placement changes how long it plays. It never changes a
recording's sample rate. A later placement covers an earlier one. The
surviving sides continue from the right offsets. Track automation belongs
to the track. [Choose whether parts of its lanes follow the clips](#automation-follows-clips).

The window shows a preview while the pointer is down. Releasing it sends
one edit. A click, a box or a cancelled drag adds no history. Undo and redo
use the actual step identity to recover selection in an editor that is
still open. A placement is identified by its own ID. A stale move or
delete leaves every selected placement alone. Even an identical paste
at the original beat has a new ID. A note is recovered
by the identity of its clip, pitch and exact start. Opening another editor
doesn't make an undo reopen the old one.

## Evidence

**Tested** in [both engines](../../crates/headless/tests/sounds.rs).
Split one recording three times while playing across a change from 120
to 60 BPM. Each of 120,000 frames matched the input bits in live playback,
the reference engine, the mix and the exported stem. The [note tests](../../crates/project/tests/continuations.rs)
check attacks and releases on independently chosen frames, also after
a save and across block boundaries. [Group tests](../../crates/project/tests/phrase.rs)
cover stale sources, overflow and a neighbor added between preview and release.

**Tested** in the simulated window with a generated WAV and MIDI while
playing. The test checks clip contents, placement times and IDs, the
whole project after undo, selection and continued playback. Separate
tests cover both directions through a meter change, triplets, small
windows, keyboard commands and accessibility actions. The full set is
in [the window tests](../../crates/desktop/tests/window/). Tests of
[batch edits](../../crates/project/tests/placing.rs) compare the results
with an independent description of what occupies each beat.

[Transfer tests](../../crates/project/tests/transfers.rs) check file
frames through a tempo change, identity, mixed lengths, stale tracks,
and the work limit. [Window tests](../../crates/desktop/tests/window/clipboard.rs)
check triplet offsets, selection and two steps back through cut and paste.
The tests use a simulated player.

**Measured** at `c52e19e` on an Apple M2 Pro. Each figure is the median of seven
release runs of one project edit on 4,096 placements on 16 tracks.
Additions came in reverse order. These timings predate the extra validation on Duplicate. This excludes the window, playback
and the time until a change reaches the speakers.

| Gesture | Before | With one index per affected track |
| --- | ---: | ---: |
| Move | 59.75 ms | 2.19 ms |
| Duplicate | 85.26 ms | 2.78 ms |
| Delete | 0.97 ms | 0.62 ms |

**Unknown** on a physical screen reader or a loaded studio machine.
The checks above do not establish latency from touch to sound or paint.
