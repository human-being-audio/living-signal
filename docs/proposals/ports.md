# Plugin sidechains and additional outputs

The [review before connecting plugins](../reviews/2026-12-27d.md)
identified cases where a change of ports could play the wrong
sound. Use one [clock](../timing.md#plugin-inputs-and-outputs)
and one call into the plugin.

## A saved route

Add `audio-ports` to what a song needs. An earlier reader must
refuse the song. Without this, it could play a key from the wrong
place, or miss a whole drum track.

A compressor on a bass track listens to a kick.

```json
{"inputs":[{"part":"000000000000000a","into":1,"seen":"Key","channels":2,"auxiliary":true}]}
```

Here `part` is the source track. Leave `port` out to take the sound
before the fader. Use `"port":"after volume"` to follow its volume,
pan and mute. `into` names the plugin input on this device.
There is at most one source for that input. Disconnect it explicitly.

An ordinary track receives hats from a drum instrument.

```json
{"inputs":[{"part":"000000000000000b","port":3,"seen":"Hats","channels":2,"auxiliary":true}]}
```

Here `part` is the source plugin device. `port` names its output.
One output may be shared. The sum on each receiving track follows
its saved order after existing groups and sends. Do not connect the
same output twice to the same track. A built-in ducker still uses
`"into":"key"`. Its key and inputs of an unknown kind remain separate.

Each route here has exactly one plugin endpoint. Store the name
last seen, channel count and whether the bus was auxiliary with
that endpoint. A future direct connection between two plugin ports
must guard each end separately. Numbers have one meaning within
a device, kind of signal and direction.

- CLAP uses the port id. Reordering and renaming keep the route
  if its id, role and width still agree.
- VST3 uses the zero-based bus index. Require the same name,
  role and width. Never try a similar name. Two buses that
  change places without any observable change cannot be told apart.
- An unavailable port remains in the song until deliberately
  replaced or removed. Say which connection was lost. Keep a
  missing output silent. Never silently promote another input.
  Removing a device or track removes references to that part.
  Moving it preserves them. One change takes one Undo.

## A running device

Check both lists after restoring state, including the arrangement
a VST3 plugin actually supplied. A fresh worker, its host and
the graph agree on an ordered list of active pairs before the
first piece. No names go to the audio thread for matching.
A restart with a different assignment must never resume the old
graph using a different port. Refuse an incompatible configuration.
Read the pinned implementations before changing the adapters.

Use real silence for unused inputs. On CLAP set the constant bit
for every silent channel of a deactivated port. Activation is
optional. A plugin that cannot be told it is disconnected can
still react to a quiet input. Say when that is the only choice.
VST3 control voltage is never an audio route. Present only the
supported one- and two-channel audio connections. Keep event
ports and wider formats separate.

One ticket identifies the entire piece. At a handover the engines
share one set of replies and a separate history for each connected
output. A request that cannot carry all inputs is refused as a
whole. Check both limits before indexing storage, including on
the worker side. An old worker must reject the new load message
before opening shared memory. A failed command can leave the plugin
running. A final refusal by a worker that is going away closes the
connection even if another reply is overdue. It cannot accept a
new piece while the old graph is being retired.

A restart checks the new panel against the saved patch, then
compares both lists of connected numbers in order. A change to
a VST3 title or bus stops processing until that check. On live
restore check every buffer width and all connected VST3 buses
before resuming. An unused bus can become ineligible without
changing the sound. The list offered at startup can then be old.
Recheck on every new connection. CLAP may change its audio port
list only while inactive.

## Keeping a connection

Use the owning device or receiving track's id for an edit.
Disconnect by number, including when the plugin cannot start.
Keep the observed width, role and name as well as any extra
fields on a move of the same plug. Changing a device's identity
cuts its old wires. A copy keeps the inputs of the device it
copies. Receivers still take their sound from the original.

If a song names one input twice or connects one plugin output
twice to one track, keep both entries and play neither. Replacing
the ambiguous connection explicitly deals with both. Keep a
damaged list as it was written, including a single object where
a list should be. Do not turn it into a playable list on save.
Refuse excessive or circular routes. A saved endpoint still
counts when a plugin is unavailable. A route with a missing part
keeps its id. Never look for a replacement by name or position.
Ask for a connected side input even when its source is missing.
Give it silence. Disabling that input could switch a compressor
to the sound on its main path.

All shares of one output must agree on its width and role. For
VST3, they must agree on the observed name too.
A fresh instance of the plugin checks the song against its own
lists before it receives sound. On a CLAP the last name seen by
each track can differ. Opening a plugin window, writing a lane or changing a
source track doesn't change which of its ports are active.

## What the engines were tested against

A simulated processor has a main pair, two keys, two additional
outputs and 256 frames of delay. Its first active port is number
three. The saved order starts with number one. In the
[graph tests](../../crates/headless/tests/remote/ports.rs) the
kick and bass first reach this processor on frame 300. The total
wait is 556. Check the pads and the actual samples at both ends.
Keep the same input open through a change of source. Only the
changed signal slides over 256 frames. Change a downstream delay
by 3,000 frames and check every output against an uninterrupted run.

The tests compare both engines with soloed and muted tracks, a
group and a return, a missing key and offsets of either sign. A
four-pass loop turns inside a block. Check Capture, reopening and
export against the samples that played. Check a shared output,
the source track muted and delays on a receiver and the master.
These are simulated checks. Listening on hardware is still open.

## Changing the running assignment

Keep the number and the settings of the device through a change
of connections. Changing the key, moving the tap across a fader
or sharing an open output uses the same worker. When the set of
ports changes, ask only the affected running plugins to return
their latest state. Allow the same half second as for Save, for
all of them together. If one is silent leave the connections
and the undo history as they were. Check Undo and Redo too.

Start a fresh worker for a different assignment. Let the old one
play the outgoing graph for as long as it can still be heard.
Its final messages, including its last save, belong to the old
instance. They must not change the state of a replacement.

While the new worker starts, or if any of its requested ports
doesn't match, follow the rule for a missing device. An instrument
and all additional outputs are silent and an effect passes through
the sound on the main path. Report the missing connections, also
at export. A missing source track is different. Its named input
still receives silence from the graph. Retain the saved connection
in both cases. State what was lost and offer disconnection.

[Worker tests](../../crates/plugin-worker/tests/rack/ports.rs)
use a private folder containing just the test plugin. At 48 kHz,
compare both sides of four stems against an independent dry render
for 96,000 frames. On the live path look for a whole non-silent
block of 480 frames on each of four notes, at the same offset from
the export. The live test does not establish a dropout rate. Check
a refused save, immediate return to an old layout, a changed width
and a second instance that should never have been asked for a save.

## In the window

Open the devices on the strip that holds the plugin. Choose
`Connections` to see the inputs and outputs beside the main pair.
An input can listen to one source. Choose where to take its sound
relative to the fader. An output can feed several tracks. Keep the
list open while ticking them. A receiver can also disconnect
the source on its own strip. Routes that could close a loop
stay out of these lists.

`New track` on an output adds a receiver with no instrument or
effects. Allocate it and connect it in the same edit. If either
would fail, leave the whole song alone. Undo removes both.
Redo restores the same track with the same id.

[Headless window tests](../../crates/desktop/tests/window/ports.rs)
walk the accessibility tree, click the controls and press keys.
They include the last tap on 64 tracks, repeated names, a master
sidechain, a refused ninth input, a starting and a missing plugin,
a new title on a CLAP port and the same number with a new width.
The tests use a substitute for the plugin. The tests of the workers
run independently. Installed plugins and a physical screen reader
remain to be tried.
