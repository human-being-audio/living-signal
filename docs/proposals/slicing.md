# A phrase and an instrument

The player asked for editable Arrangement slices and playable pads together.
The two have different jobs. [Split](editing.md) keeps a song playing through
each cut, even under a held note or through a crossfade. A pad needs the attack
at once, even on the second hit of a slipped, backwards loop.

Choose **Slice sound** on a selection. Use detected attacks, the grid or
beats from the recording as a starting point. Inspect and adjust the marks
before committing. Cut across all selected tracks together. Make one bank
per edit and leave the selection on the pieces. Undo removes the whole edit.
**Slice pads** brings the bank back. Play a pad, hit another to interrupt it
or hand the tracks back to the Arrangement. Capture puts that playing back
in the song. Use the [launch rule](../timing.md#slice-pads). The bar chosen
for a scene or a slot hasn't changed.

The pieces still refer to the selected clips. Moving, trimming or deleting
one doesn't rewrite the pads. Each pad plays new audio clips through the
source tracks. That keeps the tracks together and leaves the originals and
their files alone. Recording beats stay shared. A pad doesn't fire the
notes of an instrument that happened to be selected. Its sound starts
afresh, so a crossfade starts with the incoming reading alone.

Keep the banks in the song. Refer to a track, a clip and a MIDI target by
identity. Keep only the pairs that sound. Leave the bank's other tracks at
rest for that hit. A lost reference must never point at whatever occupies
the old position. When the bank goes away, keep what has been captured.
No patch of samples is copied.

## Playing it

1. Select the parts in the Arrangement and press ⌘Shift+T. An attack
   starts a slice. If there are none inside, start with quarters. Choose
   Anchors to use the beats on the recording, even backwards. A grid
   starts at the left of the selection.
2. Double-click the overview to put in a line or drag one. Arrows step
   between lines, Shift and an arrow move one frame. Add a line halfway
   to the next edge with A or to the previous one with Shift+A. Delete
   takes it out. Plus and minus zoom. Escape leaves the song alone.
3. Press Return with the wave selected. The pieces stay selected on the
   Arrangement. Use the four rows of pads with a pointer or with
   `1234 QWER ASDF ZXCV`. Brackets turn the page. Shift and a bracket
   choose another bank. Press B to return to the Arrangement.
4. To use a controller, choose Map, choose a pad and play a key on
   the controller. You can close the pads and still play it. To remove
   the mapping, choose that pad in Map and press Delete.
5. Space stops. Capture keeps the hits. As for a Launcher clip, changing
   the **source** of a captured hit changes the pad. Its stop stays at
   the same beat even if you change the clip's cycle. Use **Make
   independent** first to edit just one occurrence.
6. Use Pads or ⌘Shift+P to open the last bank again. Delete slice bank
   removes its bindings. The split, the performance and the underlying
   clips remain. Undo brings the bank back.

## Checks

- [Song and file](../../crates/project/tests/slicing.rs) cover a rest,
  a slipped turn, editing the wrong revision, undo, a broken bank and
  a missing reference. [Playback](../../crates/headless/tests/sounds/slicing.rs)
  compares a running song with its pieces, the lengths at two speeds,
  a retrigger, a return at 174, the ends of two tracks, Capture and export.
- [A controller in rehearsal](../../crates/studio/tests/sounds/anchors.rs)
  plays a saved mapping. [The window](../../crates/desktop/tests/window/sounds/slicing.rs)
  exercises pointer cancellation, reader actions, keys, focus, the
  shortest window and playing from page two. These checks use no
  physical controller, screen reader or audio interface.
- Unknown until a player listens on real breaks are the choice of attack
  and the short fade at a new end.
