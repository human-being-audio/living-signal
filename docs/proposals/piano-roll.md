# Edit notes together

A phrase on several tracks can contain a chord. Each of its notes may
belong to a different clip. To hear how the chord changes, the musician
should be able to change the notes with a single gesture.

## One roll, two sizes (LIV-119)

Double-click a Launcher clip body or open an Arrangement placement.
The roll docks under the tracks. The first bar of a new song opens
expanded. **Expand** and **Dock** change how much room the roll has.
Press ⌘Option+E on Mac or Ctrl+Alt+E elsewhere. Keep the same selection,
clip, cursor, lane and manual zoom. Close returns focus to the source.
Only a Launcher slot brings its own launch triangle into the expanded roll.

**Fit** uses the longest source, within the zoom limits. More than eight
bars of 4/4 starts at the working zoom. Pinching or using the zoom buttons
leaves Fit. Frame the selected pitches together where they fit. Show the
pitch range, a shared position or length, and **Mixed** for different
positions or lengths. The value lane lines up with the attacks in either
layout. At a low height the inspector becomes a strip above the notes.

For a check, start at New, press Return for the bar and again for a note.
Draw three more, select all and duplicate. Soften two hits in the copy,
dock, then Option-drag the last hit a little late. Expand, close and
reopen the same slot. Transpose just that hit. Undo should leave it late
and soft. Now open two clips of different lengths together and change
the active clip. Try each size without touching the pointer.

The expansion shortcut follows [Live](https://www.ableton.com/en/manual/editing-midi/).
[Bitwig](https://www.bitwig.com/userguide/latest/the_edit_view/) shows the
same editor in more space. [FL Studio](https://www.image-line.com/fl-studio-learning-content/fl-studio-online-manual/html/pianoroll.htm)
keeps a value lane close to the notes and makes zoom part of editing.

## Open the clips

1. On the Arrangement select several placements. Choose **Edit notes
   together** in **Clips**, or press Return.
2. The piano roll shows each distinct source once. **Clip time** means
   that each pattern starts at the left. A placement a bar later in the
   song still starts here at its own beat one. A placement's trim, offset
   and repetitions stay on the Arrangement.
3. Choose the active clip by name. Its notes are filled. Other clips have
   outlined notes in their own track colors. Change the active clip to
   reach a note hidden under another. Changing the active clip leaves
   selected notes selected.
4. Shift-click notes or Shift-drag a box over them. Command-A takes the
   whole roll. Using an arrow now moves them together. A move stops as
   soon as one note reaches the start or end of its own clip, or the edge
   of the keyboard.
5. In Velocity pull a pin or use Command-Up or Command-Down. The whole
   selection changes together. A typed velocity sets one value for all.
   Undo brings the notes and selection back. Use Ctrl in place of Command
   on Windows and Linux.

## Which clip changes

Draw a note in empty space to add it to the active clip. Renaming,
length and sounds also refer to the active clip only. Moving a note
between keys never moves it to another instrument. Each linked instance
in the song plays the changed notes. Select several copies of the same
source and it opens once.

When [cropping or making a copy independent](editing.md#editing-just-one-copy),
the roll follows the same placements. Two linked placements can become
two layers. The first selected placement of the active source stays active.
Undo can join the layers again. A placement removed from the Arrangement
leaves its source in the roll while the song still has that clip.

The [selection](../../crates/desktop/src/selection.rs) remembers the
clip id and the number of each note. Changing its key or moving its
start keeps it selected. A unison on two instruments is two notes.
Deleting a different track does not change what the next edit means.
The window keeps its choice of sources. The file format stays the same.

**Duplicate** uses one distance for the whole chord. If an extra turn
needs more room, the clips that need it grow. Each sound on them keeps
repeating at its old interval. A failure in one clip cancels the whole
edit. Selections, changing the active clip and cancelled drags have
no effect on the history.

## Change how the notes play

Choose **Velocity**, **Release**, **Tuning** or **Chance** in the roll. Use Tab
and the arrows to reach a choice with the keyboard. Return gives the
keys to the fader. Type a number there and press Return to apply it.
Escape or leaving the fader drops an unfinished number. If nothing
is selected, the value is for the next note you draw.

- **Velocity** is how hard the note begins. Double-click for 80%.
  The smallest value you can set by typing is 1 of 127. An imported
  note can be quieter, even zero. Keep that exact value when asked for
  less. Up moves from the value in the note. A tiny downward pull
  cannot round up to a harder strike.
- **Release** is how fast the key is let go. Double-click for zero.
  Both of these controls read in percent.
- **Chance** is the percentage of draws that play a note. Type
  `37.5` for 375 in a thousand. Double-click for 100%. Select notes
  from one source and choose *Roll together* to share a draw. With
  one note at 50% and another at 75%, whenever the first plays the
  second plays too. *Roll separately* gives each its own draw.
- **Tuning** reads in cents. Type a signed value such as `-12.5`.
  A semitone is 100 cents. Double-click for zero. One pin height
  either side of the center is 100 cents. A second cap means the
  value is beyond that. Keep pulling or type a value up to 64
  semitones away. The positive limit is one stored step below 64.

When a chord puts several pins in the same column, pull the nearest
cap. You can pull one past the others. For Tuning either cap works.
If two caps are in exactly the same place, the front one takes the
press. To reach the other note, select it in the roll and use the
fader. A reader can step either pin by name. Press the same pin
twice to reset it. Two different pins do not count as a double-click.

Use the arrows for steps of one. Hold Shift for a tenth or Alt for
the finest step in the song. Pull from the starting value. Shift
makes a pull ten times finer. A pull previews the changes. Let go
to commit. Cancelling it keeps the original numbers. At a limit,
Undo and Redo still belong to the last change.

A change to Velocity, Release or Tuning can give every note a single
value or move them all by one amount. Stop at the first limit in the
selection. Keep the exact differences between the notes. Carry out the
change in the [units the song keeps](../timing.md#what-a-note-says).
Use a signed difference wide enough to go from one limit to the other.

Keep each note in its own place in the file. A note that does not move
in time or pitch cannot take another note's place. Keep the unknown
fields of both. If one source already has the values asked for, keep
that source shared. Still check it when applying the edit. A change
to any selected source in the meantime cancels the whole operation.

Whether a note sounds different depends on the instrument. Bass
uses Tuning. Kick ignores it. Neither uses Release. [Plugins](../decisions/0008-plugin-notes.md)
get both values when their input allows it. A key already down
keeps the tuning of its strike. Its release can still change before
it is handed to the instrument.

## Paste a phrase

The ruler above the notes has its own cursor. Press to set it, or use
arrows for one grid step. Home is beat one. End is the end of the
longest open clip. The moving playhead, the start of the song and any
launches keep going as before.

Copy or cut with Command-C or Command-X. Put the cursor where the first
note should land, then press Command-V. The notes keep their full values
and the exact gaps between them. A copied phrase from one clip goes to
the active clip, even if the original is gone. A phrase from several
clips goes to its original sources. They must all be open in the roll.
The cursor stays put. Duplicate is the command to carry on repeating.

Each destination grows by as many whole bars as it needs. With sound,
round that length up again to a whole number of turns of the original
clip. For example a two-bar loop with room needed in bar three grows
to four bars. The sound still starts in bars one, three, five and seven.
Stopping at bar three would start the next turn a bar early. Duplicate
uses the same rule. Pasted notes take priority on their own
keys. Undo restores any notes they covered. Pasting the same notes in
place keeps the order and makes no edit. Copying clips replaces copied
notes. Text fields still use the system clipboard.

## Bring starts towards the grid

Choose **Quantize settings** in **Notes** or press Command-Shift-U.
The roll shows the proposed starts. Playback keeps playing the original
until Apply. Command-U applies the last settings to the current selection
with the current grid. Auto means sixteenths. Free only affects the
pointer. The grid still has a division.

Strength starts at 100%. A strength of 50% moves halfway from the
original start to the nearest line. An exact tie goes to the later line.
Swing puts the second line in each pair at 50% through 75% of the pair.
At 50% the lines are evenly spaced. At 66⅔% the two steps last exactly
two to one. A separate 67% stop lets the player choose that too. Bar,
Beat and triplets keep their written divisions.

For example, on an eighth-note grid the attack at 3/5 of a quarter goes
to 1/2 at full strength and to 11/20 at half strength. At full strength
with two-to-one swing it goes to 2/3. All calculations use fractions.
Durations and velocities stay put. A note cannot cross a clip edge or
another note on its key. A limit on one member holds the whole attack
together across instruments. Work from the front for earlier starts and
from the back for later ones, so adjacent notes can move together.
An arithmetic failure in one source cancels the operation.

For timing from another phrase, [copy a groove](groove.md). The
same rules for chord starts, clip ends and neighbours apply. A
groove can bring over velocity as well.

## Evidence

**Tested** in the [project](../../crates/project/tests/chords.rs) and
[window](../../crates/desktop/tests/window/chords.rs). Cases include a
unison on different instruments, a 4,096-note selection, protecting
the next selected start on the same key, stale sources and a change
of meter before applying Duplicate. A selection at a limit leaves
redo available. A shared copy limit applies when growth repeats sounds.
The project tests also cover both tuning limits in a single gesture,
zero release, two successive changes in selection order, reordering
clips, reopening and Undo. A velocity edit used to reorder an
unchanged source. That case now checks that the copy stays shared.

A [source menu test](../../crates/desktop/tests/window/sources.rs)
checks moving a placement between tracks and restoring it. Another
checks reaching the last of 16 clips in a short window.

[Note edit tests](../../crates/project/tests/note_tools.rs) check exact
swing and strength, same-key neighbours, unisons across tracks, no-op
pastes, stale destinations and shared growth limits. The [window
tests](../../crates/desktop/tests/window/note_tools.rs) exercise both
editors' clipboard, hidden sources, keyboard and pointer previews,
accessibility actions and undo. The [ruler tests](../../crates/desktop/tests/window/note_ruler.rs)
cover meter, zoom and playing while changing sources.

A [playback test](../../crates/headless/tests/sounds.rs) compares all
576,000 frames in both engines when a note makes a mixed clip longer.
The expected sound is a generated sequence at frames 0, 192,000 and
384,000 with silence between.

The [lane tests](../../crates/desktop/tests/window/chords/expression.rs)
cover typed cents, the smallest step, release down to zero, the next
note, focus, a cancelled drag, reader actions on a pin and the fader,
and two clips at 840 by 320. The stills `tuning` and `release` also
work with `--prefer increase-contrast`.

Playback and screen reader actions were simulated. **Unknown** on a
physical controller or screen reader.

### Time to change a selection

Run `cargo run --release -p desktop --example note_edits`. Four notes
start on each sixteenth. With all notes selected, raise the tuning by
five cents and put it back. Check every note each time. After four
warmups, time 20 key presses through the next headless frame. Playback
runs between edits at 48 kHz with 256 frames per buffer. The window
is 1,400 by 900 at twice scale.

**Measured** on an M2 Pro. Repeat five times per version, alternating
which goes first. The table gives the median of the five medians and
the slowest of 100 edits, in ms. The earlier version is `17047f6`.

| Notes | Earlier median | Now | Earlier slowest | Now |
| ---: | ---: | ---: | ---: | ---: |
| 64 | 1.75 | 1.56 | 2.97 | 2.90 |
| 512 | 8.08 | 5.28 | 31.62 | 8.35 |
| 2,048 | 31.02 | 6.54 | 48.37 | 10.20 |
| 4,096 | 61.86 | 8.12 | 137.70 | 11.84 |

A frame at 60 Hz has 16.67 ms. This leaves out the display and audio
hardware. It uses the opening zoom. Showing all notes at once costs
more. Other work on the machine matters. One run of the new code
during compilation took 87 ms for its slowest edit.

Keep selection and the range of the fader across the whole roll.
Only make controls for notes in or near the window, the ends of
each layer and the notes needed by Tab or a drag. A long note that
started out of sight can still cross the window. When jumping to a
new place, prepare its notes with the scroll request.

[Window tests](../../crates/desktop/tests/window/chords/pages.rs)
count the controls and check this across empty bars, zoom, jumps,
Undo and a drag out of sight and back. They also check that a note
in the middle of 64 bars sets the limit shown at either end.

### Preparing playback after the edit

Order the notes once by start and then by key. That also orders each
pitch by start. Remember the last note on each key. If two on the
same key overlap, some consecutive pair on that key must overlap.
Two notes tied on start and key cannot be valid. Report the lowest
conflicting key, as before. Keep the order of the notes in the song.

[Bounded check](../../crates/model/tests/songs.rs) of 104,976 lists
of four notes. Each has three possible starts, three keys and two
lengths. Compare with checking every pair in integer sevenths.

**Measured** separately on the same M2 Pro with
`cargo run --release -p model --example clip_edits`. Five paired
runs of 101 preparations each. For 4,096 notes in four-note chords
the median of the medians fell from 499 to 197 µs in time order,
and from 601 to 202 µs in reverse order. For a single chord it
stayed at 167 ns. This excludes making the input and drawing.

### Playing under a held note

A block near the end of a clip with one long note used to revisit
almost the whole clip. At 48 kHz and 120 BPM hold key 60 to frame
760,000. Play 4,320 eight-note chords every 100 frames from frame
96,000. Each lasts 50 frames. At frame 480,000 a 256-frame block
had to check 30,745 notes. It now gets just the hold and the
three new chords.

Keep the time search when looking back by the longest note cannot
cross a whole group of 64 starts. Also keep it for fewer than two
groups. Otherwise [prepare an index](../../crates/model/src/clip/held.rs).
For each group remember the notes still sounding just after its last
start. On each key only the last note can still be down. Read the
contiguous run at the end straight from the clip. Store a position
for each other held note. Share the index when copying the clip.

For a window starting at B, find the last complete group strictly
before B. A note in that group or earlier that reaches B must have
been down at that boundary. Check the holds and at most 63 more
starts for an end at or after B. Include new starts through the other
edge. Keep the original order. On a 64-bit build the two arrays cost
16 bytes for each boundary, including the first, and at most 127
eight-byte indices per group. They take 12,976 bytes in this example.

**Bounded check.** [17,800 windows](../../crates/model/src/clip/around.rs)
against integer starts and ends, including ties across groups and
all 128 keys. **Tested** at six buffer sizes with one-frame taps,
an overdub, a release at speed 7, four fresh entries and Capture.

**Measured** with `cargo run --release -p model --example sparse_play`
on an M2 Pro. Two sets of eleven pairs, alternating which binary
ran first in each set. Compare with `0d4a6a8` using the same example.
Times are in microseconds. Take the median across runs of 21 clip
preparations and the upper median of 96 blocks after warm-up.

| Notes | Hold | Prepare before | Prepare after | Block before | Block after |
| ---: | :---: | ---: | ---: | ---: | ---: |
| 4,096 | No | 265.65 | 265.90 | 4.88 | 4.96 |
| 4,097 | Yes | 266.67 | 282.35 | 401.00 | 5.85 |
| 34,560 | No | 2,271.92 | 2,273.13 | 4.96 | 5.08 |
| 34,561 | Yes | 2,267.83 | 2,401.60 | 4,273.31 | 6.04 |

With the long hold the slowest block went from 12,444 to 65 µs.
Without it a block of the new build took 1,987 µs once. The slowest
in the second set took 16 µs. The cause is unknown. Each message
was checked outside the timed region. These are scheduler times.
The audio device, rendering and the window are excluded.
