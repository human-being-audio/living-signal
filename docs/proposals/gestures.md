# Working with clips, notes and devices

The Launcher, Arrangement and piano roll are three places to make music.
An edit should have the same target, name, effect and Undo from each
place it is offered. A different view must never start or stop the music.

## Review the interactions

Use a small window first. Repeat at a comfortable size with the keyboard,
then with a screen reader. Record any time the player has to hunt for a
command or Undo something they only intended to select.

1. **Launcher.** Click Rolling once. Check the outline, then double-click
   the name. The notes should open in silence. Launch with the triangle.
   Turn on Live above the scenes. Now the whole cell launches. Check
   Edit and Map separately. Right-click never fires the clip.
2. **Arrangement.** Set Start to an empty bar. Right-click the clip and
   choose Place at Start. Right-click its new placement. Check that End
   scrolls to Delete clips even at 1064 × 320. Press Escape. Make a group
   selection and check that opening actions inside it keeps every member.
3. **Piano roll.** Select a chord. Right-click a selected note, delete and
   undo. Try again on a note outside the chord. Only that note should go.
   Compare the timing and velocity lanes before and after Undo.
4. **Audio.** Open a sound. From its waveform find Beat anchors and Edit
   sound. Back out before applying either. Check the same commands on
   the placement. Check linked uses and a crossfade separately.
5. **Mixer and devices.** On a track, find its devices. Move an effect and
   undo. Reset a pan and undo. In a device panel, right-click a control
   and automate it. Escape from a nested menu should keep the panel open.
6. **Transport.** Open actions during playback. Toggle the metronome.
   Check that the pointer never falls through to a scene or an editor.
   Tab to a control and repeat with Shift+F10, arrows and Return.

7. **Move a clip.** Drag Rolling from its name to the empty Drums slot
   in Break. Release and Undo. Repeat with Escape before release, then
   over another clip. Both slots should stay put. Select Rolling again
   and use Shift+F10 on the empty slot to repeat the move by keyboard.
8. **Reorder effects.** On Mix, add Drive and Echo. Drag the Soft clipper
   header across both and watch the insertion line. Release on the far
   side of Echo. One Undo should restore the order. On Bass, try to drag
   Drive before the instrument. There should be no insertion line or edit.

## What to try next

These are comparisons for the next rounds, not claims of parity.

- **LIV-120.** Compare the launch targets in [Live’s Session View](https://www.ableton.com/en/manual/session-view/)
  with [Bitwig’s clip transfers](https://www.bitwig.com/userguide/latest/acquiring_and_working_with_launcher_clips/).
  Turn a scene into a phrase, rearrange two bars and take them back to
  the Launcher. Check device routing and timing while the song plays.
- **LIV-117 and LIV-118.** In [Live’s Arrangement](https://www.ableton.com/en/manual/arrangement-view/)
  distinguish the region being edited from the objects moving together.
  Try selecting time across lanes, splitting, slipping a beat, trimming
  and stretching a break without losing the selection.
- **LIV-119.** Make a bass line under a chord progression. Try the
  [FL Studio piano roll](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/pianoroll.htm)
  for background notes, scale guidance, stamps and painting a run.
  Compare [Live’s draw and transform tools](https://www.ableton.com/en/manual/editing-midi/)
  for editing the run as a phrase. Compare [Bitwig’s note editor](https://www.bitwig.com/userguide/latest/precise_editing_notes/)
  for keyboard selection and expression on a single note. Test in a
  later clip as well as the first one. Measure how many times the player
  must change tools, change zoom, recover the selection or undo a mistake.
  A paint or erase gesture must leave right-click available for actions.

Before extending this to more surfaces, check device browser entries,
automation points, takes, routing, project commands and modal editors
individually. Text controls keep their system editing commands. The
window inside an external plug-in belongs to that plug-in.
