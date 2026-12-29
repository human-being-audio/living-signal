# Crossfade

Choose two adjacent clips on the same Arrangement track. A crossfade
starts at the first frame of the second clip. Both sounds play from
there for a chosen number of frames. Neither clip moves. The first
needs that much unused sound past the join. Never play past an edited
file boundary or borrow sound from a later repetition.

Make one independent phrase for the selection. Keep both source clips,
their other uses and the files they refer to. Keep the notes in place.
Undo is one step. A short handle, an ambiguous selection, an overlap
with another fade or a stale edit must leave the song alone.

Both placements keep their identities and lengths. They now point into
the two parts of the same independent clip. Select the same two again
to resize the crossfade. Choose Remove in the dialog to remove it. The bounds and direction
of the incoming sound stay in place. If the Launcher or other placements
now use this phrase, resizing makes a fresh copy for the selected pair.

The separate Remove crossfades command affects the selected sources,
including linked uses. It can remove the last half of a transition left
by Crop. Remove a crossfade before changing the direction or ordinary
fades of the clip. The earlier reading would otherwise still play from
the old file position.

The dialog previews the two file intervals at the playback rate.
The upper waveform loses level and the lower one gains it. Drag Length
or type milliseconds or frames. Shift and an arrow change one frame.
Enter applies. Escape closes without changing sound or history.
The window tests include keyboard, pointer and accessibility actions
in `desktop/tests/window/sounds/crossfades.rs`. The stills are
`crossfade` and `crossfaded`.

## How it sounds

For N frames, at least two at the edit rate, the new sound gets
i divided by N minus one. The old sound gets one minus that gain.
The first frame is all old and the last all new. With two identical
takes this holds the level. For unrelated sounds there can be a dip.
The first choice is linear. Do not add the usual safety fade to the
old sound at this join.

A 16,385-frame transition between 0.25 on the left and 0.25 on the
right should give [0.125, 0.125] at the middle frame. Separate fades
give [0, 0.125]. A route through another track can also let one
side play on after Stop. The [review](../reviews/2026-12-26e.md) has
the case where two equal takes almost doubled at the join.

## Keep a transition together

The incoming cut carries the other file's id, starting frame,
[gain](gain.md), direction and limits, and how many beats earlier its reading began.
The fade in of the incoming sound gives the length of the shared ramp.
Convert that ramp once, even if the two files round their boundaries
differently. The cut has all of this in its `join`. Without that a fade
in is only a fade in.

Keep both readings even after Crop removes the preceding cut. Carry
them through the Launcher, a split, an overdub, Capture and an engine
change. A seek has to find the frame in each file. A stop acts on the
pair. Fix the two origins independently across a captured loop return.

Prepare the two file indices before the audio callback. One cue carries
their ages together to the same device. The device must not have to
find a file, make a second track or allocate a buffer.

## How much sound is available

Count the outgoing age from its first file frame or the origin of its
edited interval. The edge in play order sets the limit, less any fade
out. The incoming sound must start at the join. Resolve any slip before
placing the ramp. Moving into a reversed interval shortens it at the
high file address. Stop before an existing fade out, another cut or
the end of the placement. Calculate with the two absolute frame
positions, including any tempo change between them.

At [changed speed](varispeed.md), measure the remaining sound
in playback frames. Keep both physical windows. An incoming
slip advances the reading by output frames. This preserves
fractional file positions and the samples before the join that
the filter still needs.

A prepared command checks the identities of both placements, the tempo
map, the library, the Launcher and the source clips when it takes
effect. Repeated turns and extra fields count toward one expansion
limit. Count the outgoing range again before copying it into the new
reading.

## Checks

Compare individual samples with an independent sum. Include the mix and
a stem, both engines, starts inside the transition, missing sound,
direction changes, rate changes and a stop before the ramp ends. Check
the unmodified files and the result after saving, opening and Undo.

**Tested.** `project/tests/crossfades.rs` exercises both limits,
unordered cuts, removal after Crop and stale plans. A reversed pair
allows exactly 768 frames because the new cut must leave 128 for a
fade out. The mix and stem tests in
`headless/tests/sounds/crossfades.rs` compare both engines with the
written gains. At a loop return the two origins can move by different
amounts. See the [timing contract](../timing.md#a-crossfade-on-one-track).
