# Editing a sound

Keep the WAV as it was. A cut can play a bounded part of it in either
direction and have a fade at either end. [Gain](gain.md) sets the level of each cut before the fades. [Speed](varispeed.md) changes pitch and duration together. A change to the source clip
goes to every linked placement. The [independent copy](editing.md#editing-just-one-copy)
keeps its own settings. Notes still play, including over a silent part
of a sound.

## The window on the file

The [reading](contracts.md#a-reading-as-built) of a cut says which part of the
file it plays. A cut that says neither an end nor a direction, speed or fade
is open. It plays the file from its first frame on, for as long as there is
room.

```json
"offset": "1/2",
"reading": {
  "sound": "…", "from": "11025", "to": "33075",
  "backwards": true, "fade_in": "1/100", "fade_out": "1/50"
}
```

`from` and `to` are places in the file, in its own frames. An edit is made on
whole frames of the song, so with two different rates a place can be a
fraction, such as `"3675/4"`. Round each place once to the nearest playback
frame, ties up. Without `to`, or with one behind the end of the file, it ends
where the converted file does, rounded up. At 44.1 kHz a file of 12 frames
makes 14 at 48 kHz. Rounding the end to the nearest would lose the last one.

Use the original musical start of the cut, the next cut, any written
length and the end of the turn. Count differences of rounded positions
where the edit was made. From the edit on, `from` says where an open cut
began, and its `offset` is zero. A crop can increase that later, which says
how much of the window to skip. A tempo change can move the
gate. It cannot choose a new piece of the file.

At ordinary speed and age zero play the first frame, or the frame
before the exclusive end for reverse. At age one step forward or back once. After the last frame
leave silence, including the space between the end of a short file and
the end of the bar. Turning off the last edit gives an open cut again. If a
part was missing from its beginning, `from` still says where it begins, and
not `offset`. So it sounds the same, and that part stays the same frames when
the tempo changes later.
A [crossfade](crossfades.md) uses the incoming ramp for both
readings. Remove it as a pair before using Edit sound. Removing it
alone keeps the file bounds and direction.

## Saving a return

Capture leaves linked clips together when their offsets still play the
same frame. Sometimes a sound was launched in the previous pass. A
quarter there can be longer or shorter than a quarter in the saved
take. [Count the elapsed frames](../timing.md#a-sound-across-a-captured-return)
and give just that turn its own copy if necessary. Keep the original
WAV, file frame, gain, speed, advance, direction, fades and extra fields.

At 126 BPM and 48 kHz, beat 2 falls on 45,715 and beat 3 on 68,572.
A launch from 2 is 22,857 frames in on a return to beat 1. To keep that
age on beat 1 at 22,858 the file must start at frame 1. At 44.1 kHz
each quarter is exactly 21,000 frames and the corresponding start would
need to be zero. A single beat offset rounded up cannot do both. In
this test a change to 44.1 or 96 kHz after saving gave one frame less
than a launch at the new rate. This is a limit of the stored offset.
Replaying the take at its original rate keeps the exact age.

## Fades

Write the lengths in seconds. They follow listening order in either
direction. At any rate a fade is as long as it says, to the nearest frame,
ties up. In a window that is too short for both the fade in comes first. For a fade of N frames, give the first
frame zero weight, the last one full weight and frame i the weight
i divided by N minus one. Reverse the weights for a fade out. Zero
length leaves the sound alone. Refuse a written length of one frame or
fades that overlap. A ramp that becomes one frame at a lower rate gives
that frame zero weight.

A short transition on a jump or a seek is separate. It cannot play
outside the window. A split and an engine change alone must not restart
the sound or a fade.

## One decision per source

From the Arrangement, use the first selected placement of each source
in time order. Resolve the whole source cycle there, even for a
placement that starts part way in. Inside a clip, use beat one of the
song. Process each cut up to the next one, the end of the clip or its
own end, whichever comes first. Reverse each interval in place. Leave
the order of the cuts and notes alone. A selection with one impossible
fade is refused as a whole.

## While playing

If the track already has the reading it needs, it can switch on the
next frame still open for editing. If it needs another reader, keep
the last playable window on that cut, including on a repeat, through
the [change of engine](../timing.md#a-window-on-a-sound). Moving or
deleting a cut still changes where a sound plays.

## In the window

Use **Clips → Edit sound** for the selection or **Edit sound** over
the notes for the active clip. Command-Shift-R opens the same controls.
Command-R reverses each cut straight away, including a cut that already
plays backwards. Use Ctrl in place of Command on Windows and Linux.

The picture is a preview. Playback changes on Apply. Drag the handles
or type lengths in milliseconds or whole frames. At 48 kHz, 10.5 ms
is 504 frames. Shift and an arrow move one frame at a time. A single
frame does not make a ramp, so the first step from zero is two.
Type up to three decimals in milliseconds. Round once to the nearest
playback frame, with ties up. Remove fades leaves direction alone.

Step between cuts to see each waveform. With All cuts on, only the
settings you touch carry across cuts. Turn it off to apply the draft
only to the cut on screen. A source shared by several places changes
once. Apply is a single step to undo. A change of song, history step
or playback rate closes an old preview.

## What we checked

- Tested the window with mouse, keys and reader actions. The checks
  cover a linked copy, independent reversal, two tracks with different
  settings, an invalid pair, undo and redo. Checked both themes in
  stills. Hardware screen reader use remains unknown.

- Tested with generated sound only. A 44.1 kHz WAV of 12 frames plays
  backwards through all 14 converted frames at 48 kHz. Both engines,
  the mix and the stem leave the rest of the bar silent. Reversing a whole
  file again after reopening restores the original song text.
- The [timing checks](../timing.md#a-window-on-a-sound) include a change
  of direction, a seek, three splits in one window and a handover where
  a table index would select the wrong file. An overdub keeps the
  original file frame and the exact settings through Capture and Open.
- Waveforms are overviews. At coarse scales the middle gain of a full
  256-frame block can stand for all of it when it varies by at most
  1/64. Read partial blocks and steeper fades directly. The player
  always evaluates the written gain at the actual age.
- Measured on 26 December 2026, Mac mini M2 Pro, release build. Run
  `cargo run --release -p project --example windows`. With 16 tracks,
  64 edits in a clip and 128 placements on each track, preparing
  playback tables took a median 49 microseconds over 31 trials. Resolving
  everything again per placement took 9.73 milliseconds. This measures
  control work with no device open.
