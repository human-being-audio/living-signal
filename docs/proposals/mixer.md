# Automating the mixer

[Sound design](../GOALS.md#order-of-work) starts with a knob
and a lane that both turn the same thing. This extends
[the first controls](controls.md) to the mixer.

## In the song

Use the existing address and the original value in the mix.
The [timing rule](../timing.md#lanes-on-the-mixer) gives the ranges.
The master has the reserved id `0000000000000001`. A send has an
id even when another send goes to the same place. A lane at that
address needs `mixer-lanes` in version 4. An unknown control keeps
its points and turns nothing. Removing a send or a track removes
the controls on it. Undo restores their addresses.

| Part | Names |
|---|---|
| Track, group, return, master | `volume`, `pan`, `muted` |
| Send | `volume` |

A controller mapped to the strip already knows its address.
It turns the lane if there is one and goes back to the fader
if the lane goes. A knob mapped to a particular send follows
the id of the send. Its lane disappearing removes that mapping.

## In the graph

One node follows the last device, with an output for the track
and another per send. The compiler holds each back on its way
to a sum. Earlier, separate nodes could hear the same input
thousands of frames apart. Scheduling the same point for each
would either tie up room for the later one or require extra
copies of the hand and the lane.

A target is a number by the time it gets to the strip. For
each frame with changes, settle all controls first. Calculate
the final target for each affected output and move once towards
it. Keep solo separate from mute. Closing a route silences it
even if a volume point is already on its way. The sidechain tap
still comes before the fader.

## What we checked

On Apple silicon, 27 December 2026. Tested silently.

- The [clock example](../timing.md#lanes-on-the-mixer) with a
  6,144-frame delay, three nudges and pre- and post-fader sends,
  including stems. The [engine tests](../../crates/headless/tests/mixer.rs)
  also cover seeks, loops, a latency change, two sends to the same
  return, Capture and a turn already on its way to a deleted route.
- 128 lanes moving on a strip together. The live and reference
  samples agreed. In a separate [allocation test](../../crates/headless/tests/realtime/touched.rs)
  three lanes moved while pan and solo changed for 50 blocks of
  480 frames. No heap activity was detected in playback.
- The [saved song](../../crates/project/tests/songs/4-mixer.json)
  exercises both kinds of send, gain, pan and master mute at 44.1,
  48 and 96 kHz. Checked both engines against export, then kept
  fingerprints to catch a later change in either.
- The [window](../../crates/desktop/tests/window/mix_lanes.rs) and
  simulated hardware check names, setting a value through the
  accessibility tree, typing, dragging, Undo and controller pickup.
  In particular the first send can be turned down to silence
  without deleting another to the same place.
- Fourteen deliberately reintroduced faults failed their intended
  tests, including leaving out the nudge, starting a seek at the
  base, changing the fade by one part in 200 and letting a closed
  path reopen. Listening, a physical controller and a screen reader
  are still to try.
