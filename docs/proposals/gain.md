# Gain in Edit sound

Raise a quiet take before it enters a compressor. Turn down one hit
in a loop without turning down the notes over it. No new audio file
is needed.

Use **Clips → Edit sound**, or **Edit sound** above the notes. Set
**Gain** for the cut on screen, or use **All cuts**. The picture
changes while editing. Apply changes every selected source once.
The same action can change speed, direction and fades. Undo restores
all of them in one step. [Make independent](editing.md#editing-just-one-copy)
keeps the change local to one occurrence.

Gain uses the range of the mixer. At −60 dB the cut is silent. At
0 dB its samples pass unchanged. The highest setting is +6 dB. Type
a number in dB with up to one decimal place. The arrows move by one
dB. Hold Shift to move by a tenth. Double-click to reset. A mixed
selection keeps its different gains until the control is touched.

## Time and level

Gain alone leaves the start, offset and end rule alone. A cut
starting at file frame 441 at 44.1 kHz still starts at frame 480
when played at 48 kHz. Slowing the tempo can reveal more of a long
file. Changing gain must leave that possible. Keep the exact bounds
of an existing [sound edit](sound-edits.md).

Prepare the multiplier once. For each channel, multiply the sample
from the chosen reading by the multiplier before applying fades.
In a [crossfade](crossfades.md), apply each gain to its own reading
before combining the two. The ramp still runs between zero and one.
A louder incoming cut cannot make the outgoing cut play backwards
or invert its polarity. A muted incoming cut still fades out the
other one. Keep the usual transitions for seeks and stops.

Make the join after setting the gains. Its outgoing half keeps its
own copy of the gain, just as it keeps the other file's start. That
half may outlive the earlier clip after Crop. Remove the crossfade
before using Edit sound on the joined cut.

## What the song keeps

Store `gain_tenths` as an integer from −600 through 60 on a cut
or the outgoing half of a join. Leave it out at zero. Reject values
outside the range. Reading a song cannot turn an invalid setting into full
volume. Only a separate change to the file interval, direction,
speed or fades calls for a saved sound window.

The WAV and the recording stay as they were. The same reading
goes to playback, Capture, the mix and stems. A different gain
on a second use of a file must not affect its first use.

## Checks

Tested with generated samples. The two engines, mix and stem match
handwritten levels bit for bit across a 16,385-frame crossfade. One
side is at −20 dB. The other is at −40 dB or silent. A separate
tempo change still reveals the sample at frame 47,999.

A launch removed during a take kept its gain, reverse, speed and
fade. Capture and the take both matched the expected 120,000 stereo
frames after save, reopen and export. A live change and Undo kept
the file position. The playback thread made no heap calls during
the tested changes at buffers from 32 to 1,024 frames.

Checked all 661 typed levels and their spoken labels. Window tests
cover keys, accessibility actions, a cancelled drag and mixed cuts.
These checks use no audio hardware.
