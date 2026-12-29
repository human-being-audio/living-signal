# One song, five drawings

LIV-110
builds on the [first clip](first-clip.md). Orbit is the default in the
full app. Run `just app` to try it with your songs and audio devices.
The window framework remains an open decision.

## Try Orbit

In the full window, find Play, Loop and Metronome together. Start
a scene and compare the point around Play with the position beside
it. Change the time signature and check the marks on the ring.
Start a new song and make a clip. Compare the dots on wide notes
with the velocity lane.

For a silent comparison, run the example below. Only the rehearsal
offers a choice of drawing.

```sh
cargo run --release -p desktop --example stills -- --still directions
```

## Compare the two Folios

Open the silent 64-track set with the revised mixer.

```sh
cargo run --release -p desktop --example stills -- --still directions-folio2-64
```

Launch Scene 2. Once it plays, launch Scene 4. Find the outlined
clips and read when they will start. In **Folio II** the idle clips
have a stroke on the left. Only playing clips have a progress line
along the bottom. Watch the bar under the clock.

Follow Sub 1 from 05 at the top to 05 at the mixer. The second
number is outside Stop and Back. Pull the handle down by 12 dB.
Compare its centre line with the peak on the wider stereo meter.
Press **Command–[** for Folio and **Command–]** to come back.
Check that the gain stays put, then Undo. Scroll to the next bank and
repeat with different tracks. Try **Devices** to see different gains,
pan positions and a chain of six numbered devices.

## Switch drawings in the rehearsal

The strip along the bottom belongs to the rehearsal. **Original**
uses the first-clip drawing. Click a name or use **Command–[** and
**Command–]**. **Command–\\** hides and brings back the strip.
Light, Dark and Contrast apply to the whole rehearsal. They start
with the system settings. Nothing here sets a preference.

Try the same edit with each drawing. The note, selection, Undo
history and transport stay with the song. Space runs and stops it
silently. Each of the six songs starts stopped and keeps its own
edits while the window is open. Only the visible song advances.
Switching back resumes it where it was. Treat these as scratch songs.

| Drawing | What to look for |
| --- | --- |
| Relay | Square keys, fixed-width figures and a bar under the position. Compare attack levels in the note, the vertical scale and the lane. |
| Folio | A warm page with the tools on the right when they fit. Read the note from its head to its end. Compare the needle with the thin fader on the left of each strip. |
| Folio II | The same paper and inspector, with numbered strips, a heavier fader, a scale on the pan and paired lines at the ends of notes. |
| Orbit | A point travels once around Play per bar. The attack is a dot in a rounded note. Look for the same shape on the pan, the dial and the beat anchor. |

## Compare the drawings

Begin with a different drawing each time. Leave the window, lighting
and song alone while changing the drawing. Then try the same passage
in both lights with and without increased contrast. The strip takes
36 points. The initial window leaves 1100 × 640 for the song. Also
try 1064 × 320 with the strip, then a large display.

1. In **New** find the first action unaided. With the keys, press
   Return to begin, move with the arrows and press Return to write.
   Change the length with Shift and an arrow. Undo once.
2. In **Clip** run the bar at 174 BPM. Locate the next edit, select
   one note and change velocity. Switch drawings during playback.
   Compare the printed position, playhead, scope and note edges with
   the stopped view. Check the selection and focus separately.
3. In **Break** inspect two bars of synthetic percussion loaded
   through the sound reader. Open Beat anchors, select a neighbour
   with a bracket key and move it one frame with an arrow. Compare
   the handle against the waveform. Escape leaves the draft.
4. In **Devices** find the muted track, identify the open chain and
   find how to add a device. Play, then compare the two meter bars
   with the fader and follow the scopes from Bass through Ducker.
5. In **64 tracks** launch Scene 2, wait for it, then launch Scene 4.
   Before the next bar, point to a playing clip, a queued clip and
   the bar it will start on. Scroll sideways and come back.
6. In **Inputs** find the track listening to Room 1 and the missing
   effect. Press Space and find Recording and Over. The rehearsal
   feeds its own output back as an input. It uses a test double for
   the missing effect. No microphone, speakers or installed plug-in
   are involved.

Ask the player which detail feels most carefully made and which
still gets in their way. Record the first state they misread, the
cue they used, the drawing and the window size. Repeat with the
keyboard and a physical screen reader. A passing contrast check
cannot choose a drawing.

## Make a matched pair

Use the same scene, size, scale and theme on both runs. Replace
`relay` with `original`, `folio`, `folio2` or `orbit`. The other scenes are
`new`, `break`, `devices`, `64` and `inputs`. The suffix `clean`
hides the strip. Keep captures and movies local.

```sh
cargo run --release -p desktop --features rune/tooling --example stills -- \
  --still directions-relay-clip-clean --theme dark --size 1100x640 \
  --scale 2 --settle --snap /tmp/relay-clip.png
```

Use a script and the same frame rate for a moving comparison. For
example, a script containing `[{"t":0.25,"type":"key","name":" "}]`
starts Play. Replace `--settle` with `--fps 30 --frames 120 --script
/tmp/play.json --video /tmp/relay-clip.mp4`. The example advances
the silent rehearsal in whole buffers using the movie clock. The
interactive window uses elapsed time. Neither measures real device
latency or proves frame pacing on a physical display.
