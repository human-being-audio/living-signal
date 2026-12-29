# Start with a device (LIV-113, LIV-114)

In a new song, press **Choose an instrument**. In an existing song
use the button left of Play or Option-Command-B (Ctrl-Alt-B on
Windows or Linux). **New device** also offers **Browse instruments
and effects** with the current search. Choose **Instruments**, then
**VST3** or **CLAP**, or **Plugins** for both. Type part of a name
or maker. A result shows its maker, format and role. The buttons below
the list name the destination.
**Sounds** opens the existing file search. It keeps its own query
and audition controls.

## Destination

A click selects a result. Enter or a double-click uses the named
destination. With no track selected an instrument makes a track
with that instrument first. The track takes its name and opens
its devices. In a Launcher with no scenes, include Scene 1. All
of this is one step to undo. Leave the playhead, played track,
recording controls and input devices alone. The editor is a
separate action on the device. **New clip** opens the piano roll
on that new track in the first scene or at the Arrangement start.
This is another edit, so Undo can remove the clip alone.

Keep **New track** available with a chain open. On an existing
track an effect goes after the last device unless a gap is chosen.
An instrument goes into an empty instrument position. A replacement
needs an explicit target and names what will go. Never replace
the entire rack or silently remove the next effect. A drop on a
device uses the marked edge. Instruments cannot feed the mix or an
effects-only layer. Recheck the song, layer and device on release.

A chosen gap belongs to one edit of one chain. Switching tracks or
rack layers, editing or undoing retires it. Keep the search and show
the current destination immediately. Returning to the old chain must
not revive the gap. If the destination changes during a press or drag,
cancel the gesture. A fresh press uses the new label.

## Finding a plugin

Match every word across name, maker, role and format. Group the
results by maker, with our own devices first. Keep both formats
visible for a shared name. Trim surrounding spaces and group maker
names without regard to case. Keep our own devices and plugins with
no maker separate from companies named Built-in or Unknown maker.
Their headings say **Plugins by Built-in** or **Plugins by Unknown
maker**. A new search or filter opens the groups to reveal matches.

When the catalog changes, remember folded groups and follow the
selected plugin by its format, identifier and role. A new name or
spelling can move it in the list. If it disappears, return focus from
that row to search. Nothing else should take its place under the
pointer or Enter.
An empty rehearsal has no plugin host. A running scan, a failed
file and a filter that found nothing call for different next steps.
Only offer to scan on a host that can do it. Keep the rescan button
in place and focusable while searching. Pressing it again does
nothing until the scan ends. Return must never move from Rescan to
a command that adds a device. Place rescan below the actions and
outside the scrolling list in a chain chooser. A second click in the
same place must still be safe when the first results arrive.

When a new search starts empty, the first match can become its
choice without moving the caret. The empty drop target gives focus
back to search. Losing a previous choice is different. Wait for the
player to choose again, even across another scan.

The silent `library` scene in the desktop stills example uses a
test catalog. Search for `north day vst3 inst`. The first result
is Daybreak, VST3. Load it and press **Open**. The test host records the editor
title without opening a plugin. **New clip** takes focus to the piano
roll. The recording and monitoring controls stay as they
were. The real plugin window and a physical controller need their
own check.

## Check by hand

From New song, use a VST3 instrument and a CLAP effect from the
same maker. Repeat from the Arrangement using only the keyboard.
Try a valid drop, a rejected drop and Escape. Reorder two effects,
undo the move, change the instrument and reopen the song. Check
the name, order, automation and first phrase. No sound should
start on its own.

See [Live's Browser](https://www.ableton.com/en/manual/working-with-the-browser/),
[creating tracks](https://www.ableton.com/en/manual/mixing/) and
[Bitwig's browser](https://www.bitwig.com/userguide/latest/working_with_devices/).
