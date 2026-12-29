# Controls on the devices

The [address](contracts.md#1-parameters) stays the same whether a
knob is being turned, has a lane, or goes back to its resting value.
These are the controls of sound version 1. Values are plain numbers
in the units shown. Keep their spelling and meaning with that sound.
The ranges include both ends. Oversampling is a switch. At halfway
it is on. The lane keeps the position of a physical knob, including
between the two ends. All other settings here are continuous.

| Device | Setting | Key | Range | Default | What it does |
|---|---|---|---|---|---|
| Kick | Pitch | `pitch` | 30–110 Hz | 47 Hz | The note the sweep settles on |
| Kick | Sweep | `sweep` | 0–12 turns | 6 turns | Extra cycles at the front of an ordinary strike |
| Kick | Decay | `decay` | 30–230 ms | 130 ms | Time to fall to 1/e of the level |
| Bass | Cutoff | `cutoff` | 40–6,000 Hz | 700 Hz | Opens the filter further on harder notes |
| Bass | Spread | `spread` | 0–3% | 0.7% | Detune each saw by this much in opposite directions |
| Drive | Drive | `drive` | 0–8× | 2.5× | Gain into the shaper, before oversampling |
| Drive | Oversampling | `oversampling` | Off, On | Off | Switch the higher rate in with the existing fade |
| Gate | Depth | `depth` | 0–100% | 100% | How much the closed gate takes away |
| Echo | Feedback | `feedback` | 0–90% | 45% | Share of a repeat returned to the delay |
| Ducker | Strength | `strength` | 0–16× | 5× | Gain of the sound it listens to |
| Soft clipper | Drive | `drive` | 0–8× | 1× | Gain into the shaper before its delay |

The kick latches at the strike. Let a longer decay ring for the
same number of decay times as before, and keep the original second
for all shorter settings. The echo length and the track feeding
the ducker change the graph and keep their own selectors.

Without a lane a knob edits the setting. With a lane it turns that
control, including while stopped at Start. Automate makes the lane
at the value the player already hears. Removing it restores the base.
Launching a clip does not reset a control. A plugin keeps its opaque
state. The lane keeps its original base because a later state may
hold a value it has been told to play.

Use the `device-controls` capability when a song uses the new
settings, lanes or a written base. An existing oversampling lane
alone still has the same meaning. Preserve unknown keys, unavailable
settings and their steps. An unavailable named target never becomes
a plugin number. No conversion from an earlier format.

See [when a turn is heard](../timing.md#where-a-setting-rests).

## Checks

- **Tested** each setting by itself against the unedited sound,
  then with a point, and an empty lane, through saving and opening.
  Turning the cutoff leaves a held note running. Changing feedback
  leaves repeats running. After removing a lane while playing, both
  drives play exactly what their knobs say.
- **Tested** the filter through Capture, Save, Open, a mix and
  a stem, and a known and unknown plugin base after seeking. The
  [saved example](../../crates/project/tests/songs/4-controls.json)
  fixes the mix of the two instruments at 44.1, 48 and 96 kHz.
  The plugin here is a stand-in.
- **Tested** pointer, keys, typing units, cancellation, Undo, and
  actions in the accessibility tree with the window drawn off screen.
  **Unknown** with a physical screen reader or a real controller.
- **Tested** [a hand lifting](../timing.md#when-the-hand-lifts)
  with two hands and a mapped knob, a deleted lane and a new
  run. Write from beat 2 took 0 dB instead of −32 dB when the
  choice came just after Play, before the player had sent anything.
  The first turn now reads the lane at Start. The same case
  [failed for MIDI pickup](../../crates/studio/tests/lanes/hands.rs).
  Both pass. A double click in the ruler at rest had been stopping
  the song first. It now honours the armed lanes.
- **Tested** [the Automation panel](../../crates/desktop/tests/window/automation.rs)
  in the smallest window. Tab reaches the last lane, arrows move
  between choices and Return selects one. Escape takes the player
  back to the device they were turning. Tested the gesture on
  the meter through Capture, and on the filter through release.
- **Tested** [editor gestures](../timing.md#turning-a-knob-in-a-plugin)
  from both adapters. Compatibility with installed plugins is open.
