# Playing the devices (LIV-129)

Open the devices below a strip, or from the track in the Arrangement.
Read the chain left to right. The heading belongs to the device. Pull
it to move the device, or use its actions or arrows. The controls
below the heading belong to the sound. A sweep across them must not
move the device. Scopes, delay, the peak and a missing plugin's name
stay with their device.

## Two controls at once

**X** moves to the right. **Y** moves up. The point, crosshairs and
two readouts show the same values as the controls. Start a drag
anywhere on the pad. Move relative to the current point to avoid a
jump on contact. Hold Shift from the start for fine control. Release
to keep the sweep, or press Escape to cancel. Use Left and Right for
X, Down and Up for Y. Double-click to reset the pair. A device with
one usable control offers its own range. A device with none still
has its scope.

Choose an axis by name. Reassigning the other axis to the same
setting exchanges them. This changes the assignment without moving
either control. Keep labels and units in sight, with a longer name on
request. Use a setting's own range, steps and reset value. A switch
still belongs to its button.

Our own controls have a resting value. Without a lane a sweep changes
those settings in one edit. With a lane use the value at Start while
stopped. A sweep across two such lanes, or a lane and a setting,
is still one edit. During playback a lane uses the same hand and
release rule as its fader, including Touch, Latch and Capture. A
cancelled live turn releases Touch or restores the previous latched
value. Leaving the device during a sweep also cancels the turn.
Neither can unplay the past.

For a plugin use the settings the running instance offers. Choosing
a setting without a lane explicitly adds one at its reported value,
as Automate does. Refuse if the plugin cannot give that value. Never
guess it from the middle of the range or the plugin's default.
A missing setting must not turn its neighbour.

## Sidechain

Show **Sidechain** on a Ducker and on a plugin with an audio input
in addition to the main one. Name the source or say **Nothing**.
For plugins name the port and the tap. Open the same choices and
use the same connection as **Connections**. Keep missing connections
removable. The Ducker's source is before track volume. Do not offer
extra taps it cannot hear. A feedback loop must leave the song alone.

## A check by hand

1. On Bass bring the point across the pad. Watch Cutoff and Spread.
   Undo once. Try the same sweep and cancel it. Repeat with the keys.
2. Give Kick Pitch and Decay. Swap them. Move an effect on the same
   track, change tracks and come back. Save and reopen. Check that
   the point and the assignments follow the device.
3. With the test plugin, choose two parameters with different limits.
   Compare the names, values and changes with their lanes. Try a
   missing parameter and a plugin that cannot give a value.
4. Feed the Ducker from Drums. Compare the input on a plugin before
   and after volume. Disconnect it. Undo each change. Try two tracks
   of the same name and a route which would feed back.

[Live's plugin controls](https://www.ableton.com/en/manual/using-plug-ins/)
are the reference for two parameter choosers and a separate external
source. The available controls here follow what each device exposes.
