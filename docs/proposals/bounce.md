# Bounce in place

Built locally on 27 December 2026.

Choose clips on the Arrangement, then **Clips → Bounce in place**
or ⌘Shift+B. Use Ctrl on Windows and Linux. A percentage in the
transport shows how far it has got. Press it to stop. The rest of
the song can play on. An edit cancels the print, even if undone
before the file is ready. Choosing other clips leaves the print
running and keeps the new selection.

## Where to record

[The review](../reviews/2026-12-27.md#further-along-the-road) asked
how to avoid doubling the mix. On 27 December the owner chose to
print the selected clips and instrument and keep the effects live.
Record the sound files and, for
notes, the instrument with its settings and automation. The first
effect, the track offset, sends and mix stay in the song. A stem
already has some of those in it. Turning a fader after bouncing
should still change the balance as usual.

Make a separate recording per track from the start of the first
selected clip. Include any rests between the chosen clips. Select
both parts of a held note split in two. Leave room after the last
clip for the instrument to ring out. The [timing rule](../timing.md#bounce-in-place)
keeps the start and, in the absence of a release, the exact last
beat, including between samples. A release can move the end of the
Arrangement. For example, an early track can finish sounding just
before that new end.

This is a recording of the selection in isolation. A synth can
remember notes that came before, and a player can keep changing a
plugin in its own editor. Those can make a different performance.
A recording plays at recorded speed even after a tempo edit.
The original clips are untouched, including copies in the Launcher.
Undo restores all the placements together.

## What changes in the song

The [plan](../../crates/project/src/edit/clips/bounce.rs) takes a
snapshot and makes an ordinary one-track song for each recording.
The tempo map and meter start at song zero, including automation
before the first note. Only the needed instruments start in the
offline rack. Reuse the same joins, render, disk checks, latency
removal and tail detection as playback and export. Refuse a missing
instrument or sound instead of recording a placeholder. Refuse an
intervening clip and a release that would cover later music.

The [worker](../../crates/studio/src/export/bounce.rs) streams
stereo floating-point WAV files at the output rate, one writer at
a time. It can take longer to print a clip late in a long song
because the instrument starts at song zero. The checked files have
prepared playback views before the edit is offered. Equal files
need only one copy. A stopped or failed job removes its own files.
Only when every track can play does the studio keep the new files
like a take. One new clip with one ordinary reading per track.
There is no new field in a song or requirement on a device.

## Checks

- [Song](../../crates/project/tests/bounce.rs). Tested joined
  pieces, instrument lanes, rests, a final beat between frames,
  obsolete selections and a neighbour right at the end of a release.
- [Studio](../../crates/studio/tests/bounce.rs). Tested a kick
  through Drive, a group and a send. Compared mix and stems to the
  bit through the release and checked the exact trailing silence.
  A live edit and Undo agreed over 120,000 frames after the restart
  fade. A 24-second anchored file read from disk matched on export.
  Tested lost work, Save As, moving on without the recovery folder,
  missing sources, a second identical print and cancellation.
- Tested an occupied name, a failed write, a file too long for its
  header and stopping after the worker had sent the finished edit.
- [Window](../../crates/desktop/tests/window/sounds/bounce.rs).
  Tested keys, screen reader actions, focus, selection and stopping
  the jobs separately during simulated recording.
- Unknown on a real interface, with installed instruments or a
  physical screen reader. Listening to three real breaks is still
  needed.
- All fourteen deliberately broken versions failed their tests after
  one improvement. Omitting the check for a split still refused the
  edit through a second guard. The test now also checks that the
  player is told which pieces to select.
