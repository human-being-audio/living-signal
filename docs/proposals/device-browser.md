# Start with a device (LIV-113, LIV-114)

In a new song, press **Choose an instrument**. In an existing song
use the button left of Play or Option-Command-B (Ctrl-Alt-B on
Windows or Linux). **New device** also offers **Browse instruments
and effects** with the current search. Stay on **Audio effects** to
add to that chain. From **Change** the same button keeps the named
replacement. Changing the role releases that position. In the main
browser choose **Instruments**, then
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

Use the same 120-character field and matching rules in both places.
All words must fit. Look for fragments of names and makers.
Match a role, format or type by a whole word or a prefix of at least
three letters. For example, `inst` finds instruments, `fx` finds
effects and `ec` finds Echo. Read `built in` and `plug in` as single
terms, including their plurals. A search for `plug ins` includes
effects. A literal name like Built In Reverb still comes first.
A format button always restricts the results to that format.

Our rule for ordering is to prefer fewer type matches, then more
words in the name itself. Keep the order within ties. Group the
browser by maker, starting with the group of the best match. Our
own devices come first before typing. Apply the 200-row limit to
the best matches across all makers. A VST3 called HandClap must
still be easy to find when searching for `clap` among 205 CLAP
plugins. Keep both formats visible for a shared name. Treat runs of
spaces as one and group maker names without regard to case. Keep our own devices and plugins with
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
choice without moving the caret. An empty drop target, a Browse
button that would become Add, or a vanished maker heading gives
focus back to search. In that case wait for an arrow, a new search
or a direct choice before Return can act. Losing a previous choice
also requires choosing again, even across another scan.

In the compact chooser, Down moves from search into the results.
If a scan changes the first result, Return in search waits for a
new choice or a change to the words. Keep focus on an installation
that moved or changed name. Losing a focused row returns focus to
the field. A matching name alone never identifies a plugin.
A scan cancels an unfinished press even if its installation survives
under a new name or at another position. After adding an effect or
changing the instrument, focus the new device and bring it into view.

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
[Bitwig's browser controls](https://www.bitwig.com/userguide/latest/common_browser_elements/).
