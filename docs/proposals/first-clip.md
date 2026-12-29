# From New to the first note

LIV-93, a native prototype for review. The rest of the window and the
choice of framework are open.

## What gets in the way

New leaves the mix strip and an empty surface. The route to a note
in the Launcher is Edit, New track, New scene, the empty slot, then
the paper. A player has to know that the track already has an
instrument, and that the small square in the left corner opens a
list of actions. On a 1280-point window one bar of a new clip uses
352 points. A bar number at one end and ticks of different heights
do little to tell four beats apart.

## Try this instead

Keep New empty and clean. In a song with no tracks, clips or scenes
offer **New clip** in the place where the music will go. Show the
instrument and length before committing. Keep Edit, dropping a sound
and opening a project available. Nothing starts by itself.

One press makes the same Bass track and empty bar as the existing
commands. In the Launcher it goes in the first slot of a new scene.
In the Arrangement it goes at Start. Leave the other view alone.
Undo takes the whole operation back. Repeating a press, or asking
after a track has arrived, must never add a second track.

Open the real note editor with the first bar fitted, the keyboard
on the notes and a visible place to enter a note. Use the same grid
and edit for the pointer and the keyboard. An empty selection gives
the arrows to the entry point. Return adds a note. When a note is
selected the existing arrows move it and Shift with Left or Right
changes its length. Escape leaves the selection, then the editor.
Do not intercept typing a name or pressing a control.

## How to judge it

From New, find the first action without knowing about Edit. Draw a
note on beat two, move it up, make it longer and undo the changes.
Repeat with the keyboard, then at the smallest window, with high
contrast, and after choosing the Arrangement. Check the labels and
focus order. Start again with a crowded song and check what moved.
A player with a physical screen reader and a player hearing the
instrument still have to try it. A drawing or a headless test cannot
say whether it feels good to play.

## What is in the prototype

Try `cargo run --locked -p desktop --example stills -- --still first-review`.
It opens a new song in a silent rehearsal. The notes and edits are
real. Launch draws the scope and advances the song. The example
throws the sound away and has no recovery on quit.

- Press Return twice. The first opens the bar and the second writes
  C3. Press Up and Shift+Right. The note moves up a semitone and
  grows by one step. Undo each, then the note, then the whole bar.
- For the same bar with a pointer, press **New clip**. Follow the
  row from C3 across to 1.2. Press to draw, drag the body to move,
  pull the right edge to lengthen. Launch the slot above the notes.
  Space stops the song. Close notes to see the slot in its scene.
- Start again in the Arrangement. The bar goes at Start. There is
  no scene to launch here. Play runs the Arrangement.

This is one way into the [shared piano roll](piano-roll.md). A new
first clip starts expanded. Other clips start docked. Changing view or entering Edit or
Map leaves the full-height editor. New keeps the choice of Launcher
or Arrangement and clears the previous song's Edit or Map state.
An unsuccessful New must leave the player where they were.

## What the window decides

At 1280 by 760 the same fitted bar uses 1003 points both docked and
expanded when the inspector is beside the notes. A sixteenth takes
just under 63 points. The playhead has to move with the scale, including
between two reports from the engine. At 1064 by 320 the controls
move above the notes. The roll stays mounted so the keys stay on
the selection. A manual zoom leaves Fit until the player asks for
it again.

The track, scene and clip use the existing project edits as a
single undo step. Pitch rows, the beat grid, hit testing and the
decision to give the editor the whole window belong to the app.
Rune supplies drawing, focus, layout measurements and live offsets.
Nothing here needs a new toolkit, a second note model or a change to
the song on disk.

### The transport and the keys

This revision keeps the route through the window. The same round key
plays and stops. Position, the last bar of the mix and both meters
share a display. Fit the drawing to the room or omit it. Cropping
on the right hid the end of the bar and the meters. The two view
names stay in place even when their symbols have to go.

Use the rising keys on the first action and the instrument strip.
Keep the rest of the window gray. Above the controls, a small score
shows the notes already written and the cursor in the clip. Under
the pointer, show the pitch that a press would write. Leave the
keyboard cursor alone. Show the attack at the left of a note and
its grip at the right. Carry the current pitch back to the keyboard.
Let the value under a note span its length, with the handle still
at the onset.

Try one dial for the lane being edited. In a short window it is still
a horizontal fader. Turning it up or to the right should make exactly
the same change. Use the same steps, fine adjustment, typing, reset,
range for a selection and Undo. Type the first digit, shorten the
window, then type the next digit and press Return. Both digits
must count. Keep this a proposal for the first clip until a player
has tried it.

For paired drawings use `--still first-manual` and `--still first-clip`,
then `first-manual-notes` and `first-notes`, with the same size and
theme. The latter pair shows the same eight notes. Use `first-play`
to check them against the scope. The window tests in
`crates/desktop/tests/window/beginning` press the controls and inspect
the resulting song. They cannot tell us whether a new player will
find Launch or know how to return to the full window.
