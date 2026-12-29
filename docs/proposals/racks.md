# Racks

First sound to build. Play a bass with two layers. A quiet strike
plays one. A harder strike adds a second attack. Leave one voice
clean and put a drive and a delay on the other. Open the selector
for a different attack while holding a key. Let go, then try a chord
through a note rack. Recall the sound twice in a new song, change one
of the two and compare the other with the original.

**Built and tested so far.** The song, both engines, selectors, Capture,
recovery, Bounce, export and editing chains and macros in the window.
Save a rack and load several copies from the window. A listening
test is still to come.

## What goes where

- A track can start with note racks, then one instrument or one
  instrument rack. Each of its chains can start the same way, with
  its own effects afterwards. An instrument rack with one chain is
  a way to keep a sound together.
- A note chain filters and transposes, then passes through its nested
  note racks in order. This makes a fifth on a second chain or puts
  the same octave under two different hands. A note rack needs an
  instrument after it. Plugin event output stays closed.
- An effect rack sits wherever an effect would. Its chains contain
  effects or effect racks. An empty one passes the dry signal.
  A group, return or the master can use the same rack.
- A missing instrument is silent and a missing effect passes sound
  through as before. Neither loses its role, links or controls.

[Timing](../timing.md#racks) defines the boundaries, what a selector
does to a held note and how a path joins the others. See also the
[review](../reviews/2026-12-27e.md) and the [format](../ARCHITECTURE.md#racks).

## Building a sound

To try the bass in a new song, add a track and open its devices.

1. Choose *Instrument*, then *Bass*. Under *Racks*, group Bass in a rack.
2. Choose *Add instrument chain*, then *Kick*. Set *Chain name* to
   *Attack*, *Lowest velocity* to 50 and *Selector start* to 32.
3. Choose *Devices in this chain*. Add *Drive*, then *Echo*.
   Use the arrow by the chain name to go back to the rack.
4. Close the list. In *Controls* on the rack, move *Selector* above
   31. A hard strike now adds the second attack. The rack title
   opens the list again. The end of each range is included.
5. To put a fifth above both layers, use *Racks* to put a note rack
   before the instrument rack. Add a note chain with *Transpose* at 7.

The [window tests](../../crates/desktop/tests/window/racks.rs) build
the layers, turn individual controls and check that even the last of
16 chains is reachable by keyboard at the smallest window size. The
[editing tests](../../crates/project/tests/build_rack.rs) exercise the
same operations without a window.

Wrap a device without replacing it. Its id, controls, plugin state
and connections stay its own. Add and name chains, set their ranges,
put devices inside and listen. Moving a rack moves all its children.
Removing it takes their lanes and bindings with them in the same
Undo. Bounce in place prints the instrument and its own effects.
Effects outside stay live.

[Save a rack](#save-a-rack) to use the sound in another song.

## Macros

In the rack choose *Macros*, *Add macro* and name it *Dirt*. Under
*Map* choose the cutoff of the bass. The path includes the chain
and device number. Leave *At 0%* at 0 and put `600 Hz` or `0.6 kHz`
in *At 100%*. Return accepts both ends together. Turn the macro by
dragging, with the arrow keys or by typing a percentage. To map a
second knob, choose *Map* beside *Dirt*. Use a negative amount or
swap the ends to push the other way.

The little mark below the slider shows what reaches the control.
Both numbers are [available to a reader](../../crates/desktop/tests/window/racks/macros.rs).
*Automate* adds a lane with the value the player holds, in percent
for a macro. When a macro is renamed, its lane follows unless the
lane has its own name. Removing a mapping leaves the target as it
was. Connections to plugin settings await [tests for echoes](contracts.md#what-the-audio-side-gets).

Leave the cutoff at 1,200 Hz. Halfway up, with another push of
−50 Hz, expect 1,450 Hz. Capture the turn and open the song
again. The cutoff must still say 1,200 Hz. The rest comes from
the [two pushes](../timing.md#one-macro-several-clocks).

Give the same knob a second job on a drive after a lookahead.
The [playback tests](../../crates/headless/tests/macros.rs)
compare with the final values written on separate lanes. One loop
is shorter than the lookahead. A [handover test](../../crates/headless/src/part/lanes/tests.rs)
also checks the first value for each device before the graph takes
over. A later point could hide a wrong choice.

## A take across an edit

The song held aside for recovering a take may need an earlier lane
and a new one. Include a new device with its whole family. If wrapping
the instrument kept all the old destinations, replace that section
in place. A second, incompatible instrument cannot stand beside the
first. In the **recovery copy only**, keep the earlier one in place
and put the other sound on a muted *Recovered* track with no clips
or external inputs. Give any duplicated parts fresh ids. That keeps
both sets of gestures editable without striking an extra note. Never
add this track to the live song while playing or on an ordinary Save.

## Test before listening

Use impulses and a 128 ms lookahead on one path. Count applications
of a non-linear effect on each side of the join. Repeat with live
keys, a loop, a release after moving the selector, a handover, Capture,
a saved song, stems and an export. Put a selector move on the very
frame of a strike. Try a missing plugin in the second rack. Compare
two recalls and Undo the second. The tests can check the samples and
what was saved. Whether the bass plays well needs a player.

## Save a rack

Choose *Save rack* on the rack itself. The file ends in `.rack`.
In an empty song choose *Load rack on new track* under *Project*.
On a track or in a chain choose *Load rack* under *Racks*. A note
rack needs an instrument or another note chain. Load twice and turn the first
copy's macro. Only the first should change. Undo takes out one
copy at a time.

- Keep the whole rack, its chains, devices, splits and macros.
  Our controls keep the values the player set, before automation
  or pushes. A plugin supplies its own current state, which can
  include the last turn of a lane. Ask just the running plugins
  in this rack. If one can't answer, leave the file alone. Keep
  the stored state for a missing plugin and tell the player.
  Saving leaves the song, its undo history and any unsaved plugin
  changes alone.
- Closing or replacing the song cancels a rack load, even if the
  file is ready and the studio has yet to apply it. A refused Open
  leaves the load alone. Stop on its own still accepts a ready rack.
  At close, give a rack being saved up to three seconds to finish.
- Include the [selected part of a recording](sampler.md#taking-a-rack-to-another-song)
  for each sampler, at its original rate. Verify the source on disk
  before saving. A copy already playing can outlive its file.
  A loaded rack keeps playing after both originals go away.
- Leave automation, controller assignments, pushes from outside
  and connections with other tracks in the song. Report omissions.
  A ducker needs its key reconnected. No path, plugin number or
  destination from the file can choose something in this song.
- On a track put an instrument before the effects. If it already
  has an instrument, add a track. In an instrument chain give a
  new instrument its own parallel chain. Put a note rack just
  before the instrument, or at the end of a note chain. Append an
  effect after the other effects. Refuse the whole edit where the
  sound won't fit. Keep the original devices and their connections.

**Tested.** The [file and edit tests](../../crates/project/tests/preset.rs)
load a nested instrument twice, change one copy and reopen the song.
The [parallel comparison](../../crates/headless/tests/macros.rs) sets
the two layers up on ordinary tracks by hand. Turning Dirt to 50%
gives 950 and 1,200 Hz at their filters, 4.5× drive and oversampling
on the first layer. At 48 kHz put 6,144 frames of lookahead in
front of Drive on that layer in the rack. Play four beats. Both
engines, the mix and the stem agree to the bit over 96,000 frames,
before saving the rack and after loading it into a different song
and reopening that song. Include the first strike. A fresh Drive
used to [fade into its starting mode](../timing.md#changing-latency),
changing 51 of the first 55 frames in this comparison.

The [studio tests](../../crates/studio/tests/on_disk/presets.rs)
change the selector while the file is being written. The saved
position is 24 and the new position in the song is 36. A second
request is refused while the first is underway. An edit before
a rack arrives cancels insertion. In a rehearsal, recall a rack
with its only chain closed, undo and redo while playing, then
recover the song after removing the rack file. The bass goes
silent, returns and goes silent again. Recovery keeps the rack.

With the [test plugins](../../crates/plugin-worker/tests/rack/presets.rs)
on macOS, the export after recalling two copies matches the file
from two hand-set effects byte for byte for both CLAP and VST3.
Undo, redo and reopen keep that result. A VST3 component with no
state can still have important settings in its controller. Another
test asks one of two running plugin workers for its state and checks
that the song can still hear a pending change. No third-party
plugins or audio hardware tried here.

The [window tests](../../crates/desktop/tests/window/racks/presets.rs)
save with the keyboard and load into a blank project, a track with
or without a voice and a chain inside a rack. Tab reaches **Save
rack** and **Details**. In Details use the arrow keys. The first
sixteen entries and the seventeenth are on separate pages. Escape
goes back. File pickers and accessibility here use the headless
window. Native dialogs and a physical screen reader remain untried.
