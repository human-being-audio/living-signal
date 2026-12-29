# Cut on a hit

Select clips on the Arrangement. Choose **Clips → Find transients** or
press Command-T (Ctrl-T on Windows and Linux). Start on or after the start
mark, or at the last hit if the mark comes later. Hits at the same frame
share a marker. The first track in the Arrangement supplies its waveform.

Use the arrows to change hits. Press **+** to see individual frames.
Drag the line or hold Shift and press an arrow to adjust by one frame.
Press the frame adjustment to reset it. The line stays inside the part
of the sound that plays here.

- **Set start** moves the start mark and leaves the clips alone.
- **Split** cuts every selected clip that crosses the line.
- **Trim to transient** keeps the part to the right in each crossing
  clip. Return on the waveform does the same.
- **Cancel** or Escape closes without changing the song.

The cut includes selected MIDI clips. It keeps the tracks together,
ignores the grid and takes one undo step. The files stay intact.
A clip starting or ending at that point stays as it was.

## The first 64 frames

An exact trim starts on the indicated frame. A sound entered part way
has a short [safety fade](../timing.md). That can soften a drum hit.
Choose **64-frame lead-in** to put the cut 64 frames before the hit
when there is room. The fade finishes before the hit. A fade drawn
in [Edit sound](sound-edits.md) still applies.

## What counts as a hit

Look for abrupt changes on either channel of the prepared recording,
before gain or fades. Analyse both directions when preparing the file.
A backwards sound has attacks of its own. This is a suggestion. A soft
attack can go unmarked and noise can look like a hit. Each direction
keeps at most one position per ten milliseconds, rounded up to a whole
frame, with a minimum spacing of eight frames.

Use the part of each cut that survives its neighbours, trims and repeats.
At [changed speed](varispeed.md) take attacks from the original
recording. Count from the first sample in playback order. Map the
distance to the nearest output frame, ties forward. Keep only hits
in the exposed interval. Missing files leave gaps. Convert a frame through the tempo map for that
turn. Check the conversion back before offering the edit. Use the same
project time as the Arrangement, before manual track offsets or devices.
A changed selection or revision invalidates the preview.

Limit the search to 65,536 placements, 65,536 visits to cuts and 65,536
candidate positions before merging simultaneous hits. Ask for a shorter
selection if any budget runs out. No search runs on the audio thread.

## Evidence

Tested with generated signals, including impulses, opposing stereo
edges, steady waves, fading tones, noise and overlapping drum tails.
On the 174 BPM example all eight beats land exactly. Seven of eight
offbeats land exactly and one is a frame late. Performance on arbitrary
recordings is unknown.

Tests cover a tempo ramp, backwards cuts, repeated and split placements,
mixed selections and undo. An independent comparison checks the attack
with and without the lead-in in both engines, including mix and stem
exports. The tests do not require a microphone or speakers.

Measured on an M2 Pro with Rust 1.100.1 in release mode at 48 kHz stereo.
Preparing three minutes took a median 201 ms over five runs. Twenty
minutes took 1.34 s over three runs. This includes the waveform overview
and both directions. It excludes file I/O, synthesis and rate conversion.
The two indices used 11,520 and 76,800 bytes of positions respectively
for those example signals. Repeat with
`cargo run --release --locked -p sound --example attacks -- 180`.
