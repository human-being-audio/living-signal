# Design Principles

These principles govern the interface, interaction, wording and accessibility of Living Signal. Read this before designing or changing any view, control, shortcut or user-facing string.

**Status, December 2026:** the Launcher, the Arrangement, the notes and sounds of a clip, the mixer and the transport are drawn. The palette and what color means are [decided](decisions/0003-color-is-signal.md). The typeface is still the toolkit's own.

## Core

### 1. It's an instrument
Someone may be using this on a dark stage with one hand on a controller. Launching, stopping, muting and arming never sit behind a dialog, a menu or a tiny target. The interface may miss a redraw. The audio may not miss a sample.

### 2. Dense on purpose, quiet everywhere else
Dozens of tracks on screen is the normal case.

- Use tight rows and tabular figures. No cards, hero spacing, drop shadows, gradients or ornamental badges. Don't space it out like a web page.
- Judge every layout on a 64-track project. Three tracks flatter anything.

### 3. Show what is heard
Playheads, meters and clip progress follow the sound leaving the speakers, not the audio being computed ahead of it. When the two differ, what the musician hears wins. Meters move whenever anything sounds, also while the song is stopped.

Sound can be seen wherever something is done to it. Under the name of each track, and for the mix in the transport, is a **scope**: the last bar of what was heard, drawn over itself in time with the song. What was just heard is the brightest. So a rhythm stands still while it repeats, and one track can be held against another, however late each of them is. The mix keeps its place whatever else is shown.

The devices of a track have a scope behind each of them, with the loudest of the last bar in decibels. So what a device does to the sound can be seen, and where it gets too loud. All of them are in time with each other, whatever each device waits for. Beside them is the spectrum of the track in its color, in front of that of the mix. Pictures of sound need room, so in a small window they go before anything that can be pressed does.

A key always sounds. Nobody has to press play first, choose a mode or wait for anything, and a plugin's own keys and meters work as well. Stopping the song lets go of every note and leaves the tails ringing. Pressing play again cuts them, so that a song always sounds the same from its first beat.

### 4. Queued is not playing
Asking for something and hearing it are different moments. Show both, and tell them apart by shape as well as color.

```
            Drums         Bass          Pads
 Drop 2     ▶ Break A     ◌ Reese  17   □ stop  17
```

| State | Shape | Text |
|---|---|---|
| Playing | Solid mark, progress, and all of it in the track's color | None |
| Queued | Outlined mark | The bar it will land on |
| Stopping | Outlined stop | The bar it will land on |
| Moved, because it was too late | Queued mark, changed target | The new bar, and once in the transport the bar and the cause: `18 · Serum 128 ms` |
| Recording | Solid red dot | Length |
| Missing file or plugin | Broken outline | Its name |
| Sound that was lost in a recording | Broken outline around the silence, or a broken line if that is narrow | How much: `10 ms lost` |

Show the cut-off as well as the grid. A scene stops being launchable for the coming bar before that bar is heard, and players can only learn that feel if they can see it. So each scene shows the bar it would land on if it were launched now, and that number moves on at the cut-off.

The same clip can be in several rows. Only the row that was launched shows it playing. A replacement slot is ready even if the earlier music is queued or playing. Undo brings the mark back if the original slot returns. A late slot names the device on its own path. For a scene all its tracks share the cause that held it back. Leave the name out if there is no device to name.

### 5. Latency has an owner
While monitoring, the transport shows the longest delay from an input to the speakers. Opening it shows the delay of each monitored track and names a device that takes at least a quarter of it. The song's own latency and the devices that cause it follow, longest first. When nobody monitors, the transport shows the latency of the song. A route that isn't compensated is marked where it lives in the mixer or device chain, not in a log.

Open `Latency` or `Monitor` in the transport to choose a buffer. Mark the request with a dot. Show the latest output buffer in frames and milliseconds. Keep its duration separate from the trip through a track. Show missed deadlines and dropouts separately. Arrow keys move focus. Enter applies the choice. Leave the readings visible during playback and say when the recorder is still finishing.

`Audio output` is under the buffer, folded, with what was asked for beside it. `System output` comes first and names the output that this is now. Every other one is a line of its own, with `Channels` below in pairs once the chosen one has more than two. Choosing works as it does for the buffer. The list opens at the choice. One that isn't there stays marked and says `Not connected`.

If a plugin cannot return its settings for a change of rate, name it
in Problems. Say whether the previous rate is still in use or playback
is stopped. Changing the output again or pressing Play after the old
output has gone is a retry. A second press never discards an edit.
If a plugin cannot supply settings at all, explain that a player
can reconnect their old output or remove that plugin and risk losing
its unsaved settings. A stopped output also turns off monitoring.

### 6. No taglines, no helper text
Don't explain features in the interface. If a control needs a sentence, fix the control.

- State facts, not explanations. Write `18 · Serum 128 ms`, not "Your launch was delayed because a plugin introduced latency."
- Empty states hold a short title and one action at most.
- Tooltips give the name and shortcut, or the exact error.

### 7. One name for each thing
Use these names in menus, docs, code, commands and tests, apart from established terms such as plugin delay compensation. The handoff uses "Session" and "return" in two senses each; these settle it.

| Say | Meaning | Not |
|---|---|---|
| Launcher | The clip grid | Session, Session View |
| Arrangement | The linear timeline | Arranger, Timeline |
| Grid | The step for editing notes and clips | Quantize |
| Clip time | Beat one is the beginning of each source clip | Local time |
| Note cursor | Where Paste starts in a clip | Start |
| Quantize notes | Move the selected starts towards the grid | Snap on |
| Swing | Where the second step of each pair falls | Shuffle |
| Groove | The timing and accents of a bar of notes | Template |
| Active clip | The clip that gets a new note or sound | Target |
| Linked | How many places use the same clip | Alias |
| Transient | A sudden attack in a sound, such as a drum hit | Onset candidate |
| Edit sound | Preview the speed, gain, direction and fades of one or more cuts | Sample editor |
| Gain | How loud a cut is before the track devices | Track volume |
| Beat anchors | Put beats on frames of a recording so it follows the song | Warp markers |
| Keep pitch | Change the speed without changing the pitch | |
| Anchor | A beat and the boundary of a frame in the original file | Pin |
| Speed | How fast the sound plays, with its pitch following | Time warp |
| Reverse sound | Play each cut backwards in its own place | Flip clip |
| Crossfade | Fade from one recording into another at the join between two clips | Blend |
| Fade in, Fade out | Length of the ramp at either end in playback order | Attack, Release |
| Make independent | Give each selected occurrence its own notes and sound edits | Unlink |
| Slice sound | Divide selected clips at several marks and put the sounds on pads | Chop |
| Slice pads | Play the hits from a sliced phrase, one at a time | Drum rack |
| Split at start | Divide the selected clips at the start mark | Slice |
| Crop to selection | Make each selected phrase its own cycle, including any repeats | Bounce |
| Trim start | Change the left edge and leave the end fixed | Crop |
| Slip | Move the contents inside the edges | Slide |
| Scene | A row launched as one event | |
| Project | The saved song | Session, Set |
| Take | Everything that was played in one run of the song | |
| Pass | One time round the loop, within a take. The first is pass 1 | Cycle, Lap |
| Take lanes | The recorded passes available for this clip | Playlists |
| Comp | The phrases picked from those passes | Composite |
| Join | Where one picked phrase gives way to the next | Splice |
| Older take | One that `Capture` doesn't mean any more, because a later run followed it | Previous take, Backup |
| Discard | Give up a take. Undo brings it back until the song is closed | Delete, Remove |
| Lost | Sound that never arrived while it was recorded. It is silent there | Dropout, Glitch, Gap |
| Input | What a track listens to, such as a microphone | Arm, Record enable, Source |
| Monitor | Hear the input through its track | Input echo |
| Metronome | The click on every beat, which only the player hears | Click track |
| Device | Anything in a track's chain | Effect, Insert, Processor |
| Plugin | A third-party device | |
| Back to Arrangement | Hand a track back from the Launcher | Return |
| Return | A track that receives sends | Aux, Bus |
| Group | A track that others go into | Folder, Bus |
| Sound | What a clip plays from a file | Sample, Audio, Region |
| Scope | What a track sounded like over the last bar | Oscilloscope, Waveform |
| Lane | What a song does with one thing over time, such as the tempo or a filter | Envelope, Curve |
| Point | A place in a lane, with a value | Node, Breakpoint |
| Automate | Give a setting a lane | Map, Assign |
| Mix | Everything together, and the last strip that it goes through | Master, Main |
| Over | Signal above full scale | Clip, Clipping |
| Velocity | How hard a note is played, in percent | Force, Strength |
| Release | How fast its key is let go, in percent | Release velocity |
| Chance | How often a note plays, in percent | Probability |
| Roll again | Choose new draws for the selected placements | Randomize |
| Tuning | Pitch relative to the written key, in cents (ct) | Detune |
| Buffer size | How many frames we ask the sound card for at once | Block size |
| Audio output | Where the whole song is heard. `Output` alone is where a track goes, or what the sound card last asked for | Device, Interface, Driver |
| System output | The output that is chosen in the settings of the computer | Default, Default device |
| Channels | Which two of an audio output carry the sound, such as 3 and 4 | Pair, Outs |
| Latency | Technical lag | Delay, which is always the effect |

### 8. One formatter
Every quantity carries a unit and goes through one shared formatter, so a value reads the same in a device, a lane and a tooltip. Latency shows milliseconds first. Frames belong in the inspector.

## Interaction

### 9. Controls behave like hardware
- Dragging moves a value from where it is and never jumps to the pointer. A modifier gives fine control, double-click resets, and typing a number always works.
- Every parameter shows whether it is automated, modulated or overridden by hand. One action returns it to automation.
- Turning a lane while stopped sets its value at Start. On a slope that makes a jump there and leaves the approach alone. On a hold it changes the held point. A knob newly mapped to a fader has to reach it for itself, including after Undo.

Choose `Automation` in Project or press `⌘Shift+A`. Choose how
long a hand takes over each lane. Show the setting on the lane
in the Arrangement. Tab moves through the lanes. The left and
right arrows move between choices and Return selects one.
Escape steps back to the device if it was open. Space starts
and stops, as in the rest of the window.
A hand changes A to H. Say `Held` as well
as the value to a screen reader. Give a held lane a `Return`
button. `A` in the Launcher or Arrangement returns them all.

- `Latch` is the starting choice. Hold the last turn until
  Return or Stop.
- `Touch` goes back to the lane on lifting. A press without
  movement takes nothing. A typed number, a key or a knob with
  no release holds as in Latch.
- `Write` takes the lane from Start or, if already playing,
  from now. Arm each lane separately. Return or Stop puts it
  back in Latch. Keep a lane whose value is unknown out of Write.

These choices are for this session. Only Capture changes the song
from what was played. While stopped, edit as usual.

Mixing happens under the tracks in the Launcher, not in a view of its own. Volume is one fader from −60 dB, which is silence, to +6 dB. It is pulled up and down across the meter, so that the two can be compared at a glance. A line stays at the loudest for a moment, and what is above 0 dB is red. All meters are at the bottom, side by side. In a small window the scopes make room first. What is turned is heard while it is turned, and is one undo step. `Over` lights up beside the mix's volume and stays until it is pressed.

Choose `Automate mix` beside New device on a track, group,
return or the mix. List volume, pan and mute, then each actual
send by destination, marking which is before volume and numbering
repeated destinations. Open the existing lane if it has one.
A fader, its lane and a mapped knob turn the same thing. Name
automation to a screen reader and mark it with A. Keep Solo for listening.
Accept a number with its unit, for example `−8.5 dB`, `25 L` or
`C`. During entry, a space belongs to the number. Silence leaves
a send in place if it has a lane or another send to the same return.
If a track name includes the word `to`, give a screen reader the
numbers of both tracks as well as their names for each send.

Open `I/O` beside Mix for `MIDI From`, `Audio From`, `Monitor` and `Audio To`.
The keys play one track, from all MIDI inputs and channels, as when
pressing its name. Opening the controls leaves the keys where they were.
`Sends` shows or hides the returns. With none yet it offers `New return`.
Then the plus beside the first return adds another. In a short window
bring the requested rows into view. Right-click a track and choose
`Show inputs and sends` for both. On the Arrangement the same command,
or `I/O` under the name, shows that track's path beside its devices.
The adjacent `Devices` button opens the chain even on an empty track.
Use the same names, delay, faders and feedback exclusions in both views.
Give tracks with the same name their numbers in destination lists.
If a track goes straight into a muted group or a muted mix, say
`Muted` before the name, so that it doesn't take color to see it.
For two destinations with the same name, keep the track number beside
`Muted` even when the name is too long. Speak the full name and number.

Every visible return has a row of faders under the mixer, one for each track that could give it something. At the bottom, which is where they start, they give nothing and say nothing. Above the volume faders stands where each track goes, `Mix` or a group, as soon as any goes somewhere else, and always while editing. Pressing it lists what it can go into, and `New group`, which comes in front of the track. What would send a track round in a circle isn't in the list. Count sends, groups, sidechains and additional plugin outputs together, even while a plugin is missing. If the bass ducker listens to Drums, let Drums receive the bass only after that sidechain is disconnected. Groups and returns are tracks like any other, with devices, volume, mute and solo.

**Take lanes** belongs to the source clip in both views. Show the
current comp and a row per pass, numbered from 1 in playing order.
A swipe on a pass picks just that phrase. Give the same action a
keyboard path with controls for start and end, and a way to listen
without changing the song. Name the pass, interval, lost sound and
linked microphones for a screen reader. Mark the picked parts by
shape and text as well as colour. Escape cancels a swipe or a listen.
One Undo restores the whole choice across all linked recordings.
Use *Hear pass* to listen to the original and *Hear comp* for the
current choices. Both play the selected phrase dry, with all its
linked microphones, for up to ten seconds. Neither edits the song.

Beat anchors move a phrase on every linked microphone. Say how
many microphones will change before an edit is applied. *Make
independent* keeps those microphones together. Refuse an edit that
would reach into a neighbouring pass and keep the draft open.
If the files have different lengths, say why Keep pitch is
unavailable and leave the shared beat anchors editable.

Open *Take lanes* from Clips on one placement or from the source clip.
`⌘K` opens it from the clip being edited, or from the selected placement.
A placement supplies the song tempo at its start, including any trim.
From the Launcher the source starts at the beginning of the song.
The interval controls count from the start of the source.

- Up and Down choose a pass. Home and End reach the first and last.
  Left and Right move the start, with Shift the end. Use the editing
  grid, or hold Option for fine movement. A click selects a pass.
  As elsewhere, `⌘4` frees the pointer and keeps the arrows on the grid.
  Say the selected interval as it changes.
- H plays the pass, J the comp, P picks the phrase. Keep the selection
  for another comparison. Show when a pass ends inside the selection.
- Use the square brackets to step through the phrases in the comp.
  Work on the phrase at the start of the selection. The join to move
  or fade is the one going into that phrase. Slip changes which sound
  plays there. Say how many frames the change takes. Comma and
  full stop move the join. Hold Option for fine movement.
- Offer *Link* for other microphones on the same recording clock.
  Show who is linked before a choice and let one leave with *Unlink*.
  Keep Undo and Redo available inside Take lanes.

[How a comp works](proposals/comping.md).

Above where a track goes stands what it listens to, `No input` or `Scarlett 1`, while editing or as soon as any track listens. On the Arrangement it is a microphone beside the name. Pressing it lists every channel that there is, alone and in pairs. There is no button to record: while the song plays, whatever comes in is recorded, and `Capture` keeps it like everything else that was played. Someone who has just sung something good doesn't have to have known it before.

- **What listens can always be seen.** The transport says `Listening`, or shows a red dot and how long it has been recording, in every view. A line above the input of a track is as long as what comes in is loud, also while the song is stopped.
- **Monitor** is a switch in the strip and a check box in the input menu once a track has an input. It starts off. Opening the controls leaves the current inputs alone. An audio input opens only when somebody chooses it. When on, headphones appear beside the microphone or recording dot in either view. The menu gives the delay in milliseconds once both clocks are known. Clips play on and the player hears both through the track. The meter above the input still shows what comes in.
- **A recording grows where its clip will be**, in the color of its track and in time with the song, also if that track is muted. In a loop each pass begins a new one.

The names of a track's devices stand under its mixer strip, and those of the whole mix under its own. Pressing them opens the chain at the bottom of the window, in the order the sound goes through it, each device with what it delays. An instrument is always first, and a track can do without one. Controls and pads stay with their device when it moves, and go when it goes. A change that can't be played, such as two tracks listening to each other in a circle, doesn't happen, and the transport says why.

In the device chain, Return opens the focused control, chooser or
plugin window once. Escape closes the chooser or control panel and
returns focus to its opener. Space still plays or stops outside text
fields. After **Start again**, focus the named device card while the
plugin starts. Keep that focus if the plugin stops again, away from
Delete and the next device. If its button disappears on its own,
return to the same card. If the card goes too, prefer **New device**
while that chain stays in view.

In [Device View](proposals/device-view.md), put a two-axis pad on devices
with two suitable controls. Label each axis and show its value. Drag from
where the point is, hold Shift for fine movement, or use the arrow keys.
X increases to the right and Y upwards. Assigning the same control to
the other axis exchanges the two. A plugin setting without a lane says
**Add lane**. Read the current value from the plugin before adding it.
Beside the value of an axis with a lane show `Touch`, `Latch` or
`Write`, and `Return` while a hand holds it. Each axis goes back on
its own.
Show the **Sidechain** source at the device that hears it. A Ducker
listens before volume. When its source needs a track number in the menu,
put the number first on the card so it stays visible in a narrow space.
Keep the full menu label in the tooltip and the spoken value.
Plugin inputs offer the same taps and names as
Connections. Keep the header for moving the device.

Choose `Connections` beside `Automate mix` to see a track's
plugin inputs and outputs. Show it when there is a port to use
or a connection in the song. An input chooses one track before
or after its volume. The second follows pan and mute too.
`Nothing` disconnects it. An output can go to several tracks.
Tick each one that should receive it. `New track` makes an empty
track named for that output and connects it in one Undo step.
Keep the source plugin's main output where it is. A receiving
track also lists its connections and can disconnect them.

Name the plugin and its place, the port and its direction.
Give matching names on the same side their port numbers.
Show mono and stereo. Use the name and color of the other track.
A port that the plugin keeps active with no connection says
`Always on`. A connection that cannot be heard says `Missing`.
Keep its saved name and let the player disconnect it, even
without the plugin. Removing the last wire must not strand
the focus. Arrows move through choices and Return chooses.
Escape goes back one level. Space still plays and stops.
Show a refusal in the dialog. A device that is starting says
`Starting` at both ends. Use the current port name when connected
and the saved name if the device goes away. If two connections
on the receiving track would have the same label, give each its
place in the list. Two missing plugins can have the same output.


The **Device browser** sits beside the Launcher or Arrangement.
Use the panel button left of Play, Option-Command-B (Ctrl-Alt-B
on Windows and Linux) or **Choose an instrument** in an empty song.
From **New device**, **Browse instruments and effects** keeps the
words already typed and adds an effect to the same chain. From
**Change**, it keeps the instrument and the position to replace.
Check the action before pressing Return. Select **All** to start
looking beyond the original role.
With the browser open, Command-F focuses
the device search. Without it, Command-F still finds sounds.
A click or moving focus to a result selects it. Tab, Shift-Tab and
screen reader focus update the actions below without loading anything.
Focus on a filter or a heading leaves the choice alone. After an edit,
return focus to the same result if it is still there, or to search if
it has gone. Return or a double-click acts on the destination
shown beside the results. A new instrument track and, in an empty
Launcher, its first scene are one edit. Leave playback, editors
and inputs alone. On that instrument **New clip** opens a bar in
the first scene or at the Arrangement start marker. Show format,
role and maker in the browser, including for single-format plugins. A rehearsal
without a host says so and cannot offer a rescan. See
[starting with a device](proposals/device-browser.md).

On a missing plugin, **VST3 scan** or **CLAP scan** shows the scan
for its format in the device browser. Match the saved format, ID and role.
Show a failed start separately from a successful scan.
Show files that failed separately from the device. A filename alone
cannot say which devices it contains. Keep **Rescan plugins** on a
fixed control. **Back** or Escape returns to the same device and
restores the previous search. Switching chains retires the report.
Opening details never starts a scan or changes the song. Tab from
**Back** to the results. Up and Down scroll a line. Page Down and
Page Up scroll a page. Home and End go to the first and last page.
If the scan button disappears as the plugin becomes available, keep
keyboard focus on its device. Undo from within the report returns to
the same device if it remains in the chain. If it has gone, return to
**Device browser**.

While the focus is in the device browser, editing keys belong there.
Keep the notes, selected clips and edit grid as they are. Tab moves
between controls. Escape from a result returns to search. Escape
from search, a filter, a maker or an action closes just the browser.
Space types a space in search and plays or stops elsewhere. A click
back in the roll or Arrangement restores its shortcuts immediately.

In the compact chain choosers, plugins share the list with our own devices. Show our devices first before typing. Match the same words as the browser and put names ahead of matches on type alone. Each has its maker beside its name, and its format only if the same plugin is there as CLAP and as VST3: `Pro-Q 4` by `FabFilter CLAP` and by `FabFilter VST3`. Any that still read the same are numbered. Use **Unknown maker** if a name is missing. Down moves into the results. Return in search takes the first match. If a scan changes that match or removes the focused row, wait for a choice or a change to the search. Keep focus on a surviving installation, even if it moves. Of a long list only the first 200 are drawn, and the line after them says how many more fit: `1804 more`. A plugin says `Starting`, `Missing` or `Start again` where others say what they delay. While it doesn't run, an effect lets the sound through and an instrument is silent. It keeps its name and everything that it remembers either way. If the ports in the song don't match the plugin, use the same rule as for a missing device. Say which connections cannot be heard, on export as well as in the window. A change to the active ports waits for the current settings. If a plugin doesn't answer, say so and leave the song and its Undo where they were. Files that turned out to be no working plugin are at the end of the list by their whole file name, with the reason, above `Find plugins again`. They have to fit what was typed as well.

The plugin's own state is saved with the song. A change of that state
has no separate step to undo. To record a knob, first add a lane with
`Automate`. When the plugin reports a gesture, turning that knob in its
own window works like turning the lane. While stopped, each gesture
makes one lane edit to undo. During playback, use the lane's choice
of Touch, Latch or Write. Only Capture puts the performance in the
song. An editor can change its state without reporting a gesture.
Keep the distinction even when its last touched knob comes first
in the list. Say when some of the movements could not be recorded.

If a VST3 plugin says its setting numbers changed, show its name
and `its setting numbers changed`. Keep the saved state and the
lanes. Leave that device out if it won't load. Name it again in
the export warning. If it fails during the render, stop the export.

A plugin that doesn't have its sound ready in time leaves a gap. The transport then names the one that has left the most since the song began to play: `Vital 3 gaps`.

A long sound that the disk was too slow for has gaps too. Name each one once until the song starts again: `The disk was too slow, so there were gaps in: Break`.

The song starts from the mark on the Arrangement's ruler, whichever view is shown. Pressing the ruler moves the mark to the nearest grid line. Auto uses bars. A song that is playing goes on. Pressing twice plays from there at once. `Home` puts it back at the top.

The lane under the ruler is the tempo. Press it twice to put a point there, pull the point sideways to another beat or up and down to another speed, one of them at a time, and type a number for an exact one. The button beside it says whether the tempo holds or ramps to the next point, and the line is bent the way a ramp is played. `Tempo` in the transport is the speed where the song is, and turning it sets the point in force there. The time signature beside it is that of the bar where the song is, and choosing or typing another one holds from that bar on. Both can change while the song plays, for everything that is still ahead.

`Controls` on one of our devices shows its [settings](proposals/controls.md)
in their own units. A knob with a lane says Automated. The knob and
the fader under its track turn the same control. Without a lane a
turn is an edit, including during playback. Type a value with or
without its unit. A switch says On or Off. `Automate` lists the
settings and gives the chosen one a lane at its current value.
Removing the lane brings back the resting value.

`Automate` on a plugin lists what a song can turn on it, with what was last touched in the plugin's window on top. Choosing something gives it a lane under its track, which begins where the plugin has it now, and a fader under the track in the Launcher. Every value reads as the plugin calls it, and a typed one means what the plugin says it means. A lane works like that of the tempo: press it twice for a new point, pull it, type it, and let it hold or go in a line to the next. Turning the fader while the song plays is playing, which Capture keeps. While the song is stopped it changes the lane where the song would start.

If a lane names a setting its device cannot address, keep the points and
show the value with `inactive`. The Launcher shows a broken link to
leave room for the name. The screen reader says `inactive` in both
views. Give it a numeric scale that includes all its points. Only a known switch says `On` or `Off`.

The strip under the ruler is the loop. Pull its middle or its ends, or pull anywhere else to draw a new one, which turns it on. `Loop` in the transport and `L` switch it on and off. While the song loops, every place shown is a place in the song: the position comes back with it, and a scene that will land at the start of the loop says so.

`Metronome` beside it and `M` switch a click on and off. It sounds on every beat of the time signature, higher on the first of a bar, and never gets into the song, a take or an export. It is a setting of the player: it stays on when another song is opened, is no step to undo, and is off when the program starts. The button has a shape and no word, because the smallest window has no room for one. See [the metronome](proposals/metronome.md).

Notes and clips behave alike. Pull the middle to move and the end to stretch, together if several are selected. They stop at an edge without changing how they lie to each other. A new one wins over what it covers.

On the Arrangement, pull the left edge to trim. Hold Command while pulling the middle to slip the contents inside the edges. A short line with caps shows the split point inside a selected clip. The Clips menu beside Grid lists the actions and their keys. Leave out sound-only actions when there is no sound in the selection. A plus button in a track header adds and opens a clip when the bar at the start mark is free.

**Automation follows clips** in Clips is a switch. Say On or Off and give it a checked state. When on, show a line between two points beside Clips. Bracket the selected spans in each open lane that has points. Say how many clips are selected on that track. Moving to another track must never guess which control to turn.

A chain and a count beside a clip name mean it is linked. Count the placements, slice pads and Launcher slots that use it, including this one. When space runs out, keep the name. The description and tooltip still give the count. Choose **Make independent** in Clips before changing just one occurrence. Choose **Crop to selection** to also give it a cycle the length of what plays. Keep an open editor on those placements through undo and redo. One source can become two layers and join again.

**Find transients** in Clips shows a waveform in playback order. Mark the attack with a line and two caps. Give its number, the track, the project frame, the adjustment in frames and the count of clips that cross it. The waveform has a slider role. Provide buttons for stepping, zoom and a 64-frame lead-in.

**Slice sound** in Clips shows the whole phrase above one close view in
playback order. The marks are a draft. Offer Transients, Anchors and
straight divisions from quarter to thirty-second notes. Say how many
marks were left out and how many slices and pads will be made. Give the
selected line a slider role, its frame and its place in the list. A
cancelled drag restores its exact beat. Confirm once for all tracks.

Open **Slice pads** on the first hit. Keep Pads beside the two views
while there are banks. Show sixteen at a time with numbers and keys,
a short waveform where it fits and any controller in place of the wave.
Give the full duration and mapping to the reader. Name rests. Give
playing, learning and keyboard focus distinct marks.

**Crossfade** in Clips works on two adjacent clips on one Arrangement track. Show the outgoing waveform above the incoming one. Name both, show the gain lines and use the track color for the sound coming in. Show the limit and give the length in both ms and frames. Start at 10 ms or the most that fits. Reopen the same pair to adjust or remove the join. A crossed mark and the spoken word Crossfade identify a clip with a join. Keep the two placements selectable. The crossed lines in the waveform mark the actual overlap.

**Remove crossfades** in Clips or above the notes removes them from the source clips, including their linked uses. Keep this command available after Crop leaves only the incoming cut. Give it the place of Edit sound above the notes until the last crossfade is gone.

**Edit sound** in Clips works across tracks. The same button above the notes works on the active clip. Draw the waveform and its two handles in playback order. Show a left arrow before the clip name if any cut plays backwards. The description also says whether it has fades. Show how many places share the clip. **All cuts** applies only the controls that changed. Turn it off to edit the cut in view. Leave unlike values as **Mixed** until touched.

**Beat anchors** shows the original file in recording order, even on a
reversed cut. Number frames and quarter notes from zero. Show which anchor
is selected, its exact beat and frame, and how many cuts share the change.
Give the waveform a slider role. Let a player pull the selected anchor to a
frame, type either number, step, insert and remove. Apply is one step to
undo. Cancel leaves the song alone.

Start a whole recording with two anchors fitting the file to the clip.
For a cut from a longer recording, use the song's starting speed to suggest
the file's length in beats. Pitch follows speed until **Keep pitch**
is on. Let the player tune the shared recording up or down an octave in
cents, by typing or stepping. Say when the originals are being read.
Let them cancel and leave the playing song alone. Cuts of the same
recording in the source clip share the new anchors. Let a player link
matching recordings in selected clips explicitly when they came from one
clock and have the same first frame. Refuse a link if Capture knows
their first frames differ. Keep this off until they say so. **Make independent** here gives
just this cut its own anchors. In Clips it gives each chosen occurrence
its own clip and anchors, keeping cuts together within that copy.
**Stop following** keeps the file interval at original speed. Show
**Follows beat** in place of a fixed speed while a map is in use.

**Gain** sets the level before the track devices. Keep the same range and steps as Volume. Show zero with a line and silence with −∞ dB. The waveform follows the draft. Show changed gain after the clip name and in its description. In a short window, put Fade in and Fade out side by side in the chosen units. Keep both times available to the screen reader.

**Speed** changes pitch with duration. Use the same percent or exact ratio above the notes, in the preview and in the Arrangement. Keep the clip name first if space is short. Give the full value in the tooltip and the description. Underline the active preset and tell the screen reader it is checked. The marker on the slider gives original speed. Show the duration of the reading. Keep the clip's boundaries. Say when an original is loading or unavailable and keep Apply out of reach until the change can be made.

Pull from empty space on the Arrangement to select across tracks. Shift adds to the selection. Over the notes of a clip a plain drag draws a note, so use Shift to pull a box. Shift-click toggles one item. Undo and redo bring back the selection of that edit in the open editor. Selection alone leaves the song unchanged.

Pinch or use Ctrl and the mouse wheel over the time you want to see. The Arrangement and the clip have their own zoom. The buttons zoom around the first selected start if it is in view, otherwise around the middle. At either end the view stops where the song or clip ends. Zoom never adds a step to undo.

[Grid](proposals/editing.md) sets one step in both editors. Auto follows the zoom on the Arrangement and uses sixteenths for notes. A fixed step can be a bar, a beat or a note division, including triplets. The T stands for triplet. Moving by whole steps keeps the original feel. Hold Alt to pull freely. An exact start between sixteenths is read as the beat and a fraction. On the ruler, Alt sets the start mark freely. Its arrows move one step.

To [edit notes together](proposals/piano-roll.md), select the clips on the Arrangement and press Return. Each distinct source appears once in clip time. The active clip has filled notes. Other clips have outlined notes. The checked menu of sources can bring any note to the front. Selection is independent of which source is active. Each clip has an end line. Choose a different source to draw beyond a shorter clip.

The ruler above the notes has a **Note cursor**. A triangle and a dashed line mark it. The solid line moves with playback. The cursor stays in clip time and does not move Start. Press or pull on this ruler, or use its arrows, Home and End. Hold Alt to place it freely.

**Notes** at the left of this ruler opens the actions for the selected notes. **Quantize settings** previews one change for all the open clips. Strength says how far the notes move. Swing says when the second step in each pair falls. The count says how many notes would move. Apply keeps the settings for this window. Escape cancels.

**Copy groove** remembers one bar from the selected notes. Show the step on a **Groove** button by the way out of the roll. **Apply groove** previews the borrowed timing. Velocity starts at zero percent. [Peaks and ticks](proposals/groove.md#read-a-groove) show the accents against the grid. A triangle and numbers identify the step being read. The arrows visit even those that share a pixel.

Both previews take a click, a relative pull, a double-click to reset or a typed percentage. Shift makes a pull ten times finer. Return on a percentage applies the preview. While it is open, Delete and Backspace cannot delete notes. Typing a digit cannot launch a scene.

The fill in a note always shows how hard it starts. Above the roll choose **Velocity**, **Release**, **Tuning** or **Chance**. Underline the choice. The pins and the fader show that value. A pull or step can stop at a limit. It never moves the other way, even for a note softer than the fader can set. When sound controls need the width, give the lanes and zoom their own row. Release starts at zero. Tuning stands above or below a center line. A second cap marks a pitch outside the scale of 100 cents either way.

Pull a pin, or the note itself while holding `⌘`. Where pins overlap, take the nearest cap. If two caps coincide, the pin in front takes the press. Double-click the same pin to reset it. The selection moves together and stops at the first limit. The pin you pull gives the value beside it. The fader gives the range. Pressing a pin or choosing a lane hands the keys to the fader. Type a single value to set them all. With nothing selected this sets the next note. [Note controls](proposals/piano-roll.md#change-how-the-notes-play) give the units and limits.

**Chance** reads from 0% to 100%, down to tenths of a percent. Reset to 100%.
A note at zero stays visible and editable. Read a note's chance and
whether it rolls with other notes by keyboard and screen reader.
In Notes choose *Roll together* or *Roll separately*. The first
shares a draw within each source. It leaves each percentage alone.
Use equal chances to get all or none of a chord. In Clips, *Roll
again* changes the draws of the selected placements, including
the connected pieces of each split. Keep the selection and give
one step to Undo. The same command works from the keyboard.

**Bounce in place** makes one recording per selected track from
the clips and their instrument. Choose whole splits together. A
rest between two chosen clips stays in the recording. Effects,
sends, mix controls and the track offset still work as before.

Show progress and **Stop bounce** while it runs. Let the player
keep working. An edit to the song cancels the result. Change all
the chosen places together or leave them alone. If the player
still has the originals selected, select the new recordings. One
Undo brings back the clips as they were, including their joins.
If an export is running too, stack their Stop buttons in the
transport. In a narrow window show **Bounce** and **Export** on
the two buttons. Keep both full descriptions for a screen reader.

**Find sounds** lists WAV files below a folder the player chooses.
Show the file name and the folder it is in. Match each word of the
search anywhere in that path, ignoring case. Keep the number that
match and the current place in view. A change of choice stops an
audition. Moving through the list stays quiet.

**Audition** plays up to ten seconds once. Show the waveform, duration,
rate and channels of the checked file. The waveform chooses where to
begin. **Stop audition** leaves the song playing. **Add to new track**
puts the whole file at Start in the Arrangement, even in an empty song.
One Undo removes that track and clip together.

A sound file is dropped where it should be: on the Arrangement, on a slot, or on the notes of a clip that is open. While it is over the window a line or a frame shows where it would land. The clip that it gets has its name and as many whole bars as it needs. Several files go one below the other. `Sound` in an open clip does the same with a dialog. Reading a long file takes a moment, and nothing waits for it.

What a sound looks like is drawn where its clip is, in time with it. If the file is gone, the clip has a broken outline and is silent. Everything else plays, and the song names what is missing in the place for problems. Whoever puts the file back only has to press Play.

Where a recording is silent because nothing arrived, a broken outline goes around that silence, in the color of the wave. Silence that was played has none. If it is narrower than five points, a broken line stands in a gap of five, so that it can be seen in a loud wave. Marks never cover each other, so many small places close together share one, and the words count all of them. The name of the clip says how much of it is lost where it is placed, `Take 1 · 10 ms lost`, for one turn if it goes round. A moment that both sides of a crossfade have lost counts once. [The marks](proposals/takes.md#where-a-recording-lost-sound) follow every edit of the clip.

**Sampler.** Choose *On keys* in Find sounds or on one piece
in Sound edits. Start on a new track. In a sampler's *Controls*,
*Find sound* chooses a source for that instrument and *Edit sample*
opens the current selection. Show the destination, the file name,
its rate and length, and the waveform in file order. Keep a visible
start and end even when the sound is reversed. *From* includes its
frame. *To* is the first frame left out. Count from zero.

Move either end in frames with the arrows or type it. Pull an end
on the waveform. Use plus and minus to zoom. Keep the original
direction, speed and gain of a cut. Changes stay here until
*Apply*. Show what needs fixing if the selection won't fit.
*Audition sample* plays at the original key without running the
song or changing it. Show the selection length in original frames
and the full duration at the root key before tuning. The cursor
follows the frames being heard, including when only ten seconds
can be auditioned. Changes to the selection stop the audition.
Space still plays or stops the song. Escape discards the draft.
Apply is one Undo, even when it adds a track and a sound.

Root key starts at C3 (60), Tune at zero cents. With One shot
off, Gate releases the voice when the key lifts. Tell the player
which is active. These three controls act on the next strike and
can have automation or a macro, like the other instruments.
See [Sampler](proposals/sampler.md).

**Racks.** Call a rack's parallel paths *chains*. Name a chain by
its place and its name. Keep each device's controls, connections and
editor with the device in its chain. A path through several racks
has to make sense by ear, including two devices of the same kind.
*Selector* chooses a whole position from 0 through 127. Give both
ends of every range, in key numbers, attack velocity or selector
positions. Include the units when a value alone would be ambiguous.
Creating a rack around a device keeps its controls and Undo takes
the rack off again. In a recovered performance only, a muted
*Recovered* track holds a second sound if two incompatible versions
of an instrument both have recorded gestures. See [Racks](proposals/racks.md).

In the device strip, *Racks* groups a device or puts a note rack
before an instrument. A rack's title opens its chains. Open one chain
at a time in the strip. Give a way back to its rack. *Ungroup* takes
a single chain out of a rack, including its children. Its split, ranges
and selector go with the rack. Offer Undo. **Velocity** uses percent
to three decimal places where needed to tell adjacent values apart.
**Transpose** is in whole semitones on note chains. Let a person type
an end of a range, keep the other end still, and explain a crossed
range before applying it. Return accepts and Escape cancels.

In a rack choose *Macros*. Name each knob. Under *Map*, choose
the chain, device and setting, then enter the signed push at each
end of the macro. Use the target's units. Swapping the ends turns
the effect of the knob around. Keep the original setting accessible.
Show what the player holds on the knob, and where a push takes it
with a second mark and the word *Heard*. Name both values for a
screen reader. Show the position of a macro in percent. Use the
same values on its lane. *Remove mapping* leaves the held value
where it is. Name any missing targets and let their mappings go.

Choose *Save rack* beside *Macros*. Report the file name. If
connections stayed in the song or some plugins were unavailable,
show a *Details* button with a count. Make each line accessible
with the arrow keys. Escape goes back. Under *Racks*, *Load rack*
adds a sound in the selected chain or on the track. It keeps any
instrument already there. *Load rack on new track* in *Project*
also works in a song with no tracks. A note rack needs an instrument
first. Go to the new rack when the file is ready, unless the player
has moved on or the song is playing. Undo takes out the whole copy.
See [Save a rack](proposals/racks.md#save-a-rack).

### 10. Undo instead of asking
Do it, then let people undo it. Confirm only what can't be undone. When something comes or goes, whatever is about something else stays with it: the devices that are shown, a list that is open, a name that is being typed, the clips that are selected, a meter that is still falling, a pad that is being given something to do, and the focus of the keyboard. While the transport is running, nothing opens a dialog, takes focus, or scrolls away from what someone is editing. The one exception is quitting or closing the project during a recording, which asks once. Problems wait in one quiet place, the most serious first: what can cost somebody their work, then what the song sounds without, then what somebody asked for and didn't get. The place says how many there are, and pressing it shows all of them. None takes the place of another, unless it is about the same thing, and each stays until somebody has dismissed it or it isn't so any more. `Esc` dismisses the first. When a damaged song can be repaired, open it and name what was kept, left out or set back. If it must be refused, say why and leave the current song alone.

What is done to the whole project is behind its name in the transport: `New`, `Open`, `Save`, `Save As`, `Find sounds`, `Load rack on new track`, `Automation`, `Export` and `Takes`, and `Problems` while there are any. Nothing needed on stage is. An export says how far it is, `Exporting 40%`, or what it can't begin without, `Waiting for Serum`. Pressing that stops it. With too little room for those words it says `40%` or `Waits`, and `Done` once it has ended. It makes room before the name of the project does, and a screen reader always hears all of it. So all of the transport stays inside the smallest window while an input is heard or recorded.

What has gone wrong is told in the transport until somebody dismisses it. Where there is room that nothing else has, the first problem stands there in words, after `3 problems:` if there are more, and is cut where the room ends. With too little room for that, a small mark under the name of the project says `Problem`, or how many there are, because the first letters of a sentence tell nobody anything. Pressing either shows all of them in full, and so does `Problems` in the menu behind the name. A screen reader always hears the sentence. Nothing in the transport moves when a problem comes or goes.

**A song changed elsewhere.** Keep both versions. If a file changed
since Open or Save, leave it and its backup alone and say in Problems
“The song on disk has changed or is missing. Use Save As to keep both versions.”
If recovery cannot match the original song, say
“Recovered a copy. The original can't be verified. Use Save As to keep this song.”
Add “(copy)” to the name. Keep the music editable and let Save ask
where to put it. A successful Save As gives it its new name.
Undo cannot make the old file safe to replace. When Open or New
has to wait for this copy, say “Use Save As to keep this copy.”
A take still comes first. Ask for Capture before Save As.

**Files left on disk.** Discard keeps a take for Undo until the
song closes. If the keeper cannot check another recovery record, say
“Private files may stay on disk. A recovery record can’t be checked.”
in Problems. A failed removal is a separate problem from a failed
save. Dismiss silences the same warning through edits and retries.
Check again on the next Discard. Clear the warning after a successful
retry, or when Undo leaves nothing to remove. The size in
Takes counts the takes of this song, including Undo. It says nothing
about files left by earlier sessions.

**A long take.** When a recovery checkpoint reaches three quarters of
a [Capture limit](timing.md#note-chance), add one entry to Problems.
“This take is nearly full. Stop and capture it soon.” Keep playing,
leave focus alone and make the same words available to a screen reader.
Clear the warning when the run ends. A failed checkpoint is a separate
problem and must still be reported.

**When a full take could not be saved.** Keep Capture available while
the whole take is in memory. After reopening, say “The full take was
too large to save.” or “The full take could not be verified.” If the
keeper wrote a checkpoint of that performance, say how long it ran
when known. Otherwise say “No earlier part was verified.” Use the
same words in Takes, Problems and the spoken result of Capture. Never
show these messages just because a file is missing.

A full take can fit in the recovery song after a player removes a
large device, yet still be too large to keep as a separate take.
In that case say “The whole take was verified in a separate recovery
copy.” A live checkpoint would understate what was saved.

Show the explanation when the player moves to the row by keyboard.
Read it again on each failed Capture even if it is already on screen.
Discard clears the problem for that take. Undoing Discard restores
the explanation if the file is still missing. When Capture reads a
returned file successfully, retire the old refusal even if a removed
track prevents Capture. Show the current problem instead. Undoing
Capture or restarting keeps the old refusal cleared.

Open waits for the newest uncaptured take. Stop if still playing, use Capture, then Save or Undo before opening another song. [Older takes](proposals/takes.md#what-is-built) stay with their own song. A failed Capture keeps the take available to try again. If a later edit overlaps the take or removes a track or control it needs, explain how to undo it. Recovery opens the latest version. Undo of `Later edit` returns to the version that can take the performance. Open doesn't wait for sounds that are still being read in: the new song names those that didn't get into the one before, and what that one was saved without.

`Capture` means the last run and never changes its place. When older takes wait, `2 older` stands under it, and nothing else tells of them. Pressing that lists every take, the newest first: when it was played, for how long, its tracks, its size, `Capture` and `Discard`. The date is there only if it isn't today's. The size of all of them on disk is on top. A size or a length that nobody knows is left out. Under a take that has lost sound stands how much and where, `10 ms lost at 17.3`, or `1.3 s lost in 4 places, the first at 17.3`. Why a take can't be captured is said under that take as well as in the place for problems. `Discarded takes stay for Undo until the song is closed` is a fact about the disk too, so it stands there and nothing asks. The list stays open while the song plays. The arrows go through it, `Esc` closes it, and focus goes to the next take when one goes. `2 older` is lower than anything else that can be pressed, because the strip has no more room, so `Takes` behind the name of the project opens the same list. See [the list](proposals/takes.md#the-list-in-the-window).

A take that went round a loop has a second line: `3 passes`, `Capture means pass 2`, and which of them the song has. Pressing that shows its passes under it, the newest first, and those of one take at a time. Each has its number, how long it was played, its tracks and `Capture`, and says if it is `Not whole`, how much of it is lost, which one `Capture` means, and if it is `In the song`. People count from 1, so the first pass is pass 1. Commands and files begin with 0. Six rows are seen at once at most, so that thousands of passes push nothing away. Capturing one leaves the take where it is, and both lines say what the song has now. Right and left unfold and fold the passes, and `Home` and `End` go to the newest and the oldest. See [the passes in the list](proposals/takes.md#passes-in-the-list).

New waits for the same things as Open and says so in the same words. A new song has no tracks, scenes or devices. It goes at 120 BPM in 4/4, is called `Untitled`, and Save asks where to put it. It holds nothing that somebody would have to delete first. `Edit` shows how to add a track. The jam opens only when the program starts with nothing to recover.

In the [piano roll](proposals/piano-roll.md) every clip uses the same keys,
ruler, grid, note handles and value lanes. Existing clips open docked under
the Launcher or Arrangement. **Expand** fills the workspace. **Dock** brings
the tracks back. Use ⌘Option+E on Mac or Ctrl+Alt+E elsewhere. Changing the
layout keeps the open sources, note selection, cursor and chosen lane. Neither
the song, transport nor Undo changes. **Fit** uses the longest open source.
Zooming by hand leaves Fit until it is chosen again. Keep the entry pitch in
view on resize. At the smallest height the editor may take the available
space. Keep the way out in sight.

**Clip and Devices** share one editing space. The clip names its
track and offers **Devices** in the dock and when expanded, also over
a waveform. The chain offers **Clip** with the phrase to return to.
Changing the track under inspection leaves that return destination
alone. Closing the chain or pressing Escape there returns to the
phrase. Finish a search or a device control first. Switching between
Launcher and Arrangement docks an expanded roll and leaves it
editable. Closing it in the other view goes to the same track.

Use ⌘Option+4 for Devices and ⌘Option+3 for Clip on Mac, Ctrl+Alt
with the same numbers elsewhere. Keep Tab and Shift+Tab for focus.
Keep the source, zoom, place on both axes, selection, cursor and
value lane. A different size can still bring the entry pitch into
view. The clip's track is the target for adding an effect while the
clip is open. An existing instrument takes an explicit replacement.
Changing panels alone never changes who plays the keys or which
source is heard. Opening another song forgets the way back, even
when both copies contain the same tracks and clips.

A fresh empty song leaves Edit or Map, stays stopped and gives the keys
to **New clip**. Return makes one empty bar on a new Bass track in the
current view and opens it expanded. The manual steps in Edit stay available.
An expanded Launcher clip can launch only its own slot. Moving that
slot carries the open roll with it, including through Undo. Removing
the slot closes the roll even if a link survives. An Arrangement
placement has no launch button.

The outlined step shows where Return adds a note. The arrows move it
in time and pitch. Shift with Left or Right changes its length. On an
existing note Return selects it. The same keys now edit the selection.
Escape leaves the selection, then returns to the slot or placement.

Quitting never asks whether to save. The work is kept and there again the next time, as unsaved as it was.

At startup, try available recovery records from newest to oldest.
Stop at the first one that can be read. If any were skipped, say
“Opened earlier work. A newer recovery record can't be read and is still on disk.”
in Problems. Keep the warning about Save As too, if it applies.
If the song is safe again but the earlier record could not be
retired, say “The earlier recovery copy couldn't be removed. It may
appear again.” Keep the warning until cleanup succeeds.
If none can be read, report the first error. Leave unreadable work
on disk.

Never replace a song in progress with a second
recovery record. Leave the current song open and the other copy on
disk. If asked to do this, say “Unsaved work wasn't opened. Recover it at startup, before working on a song.” in Problems.

### 11. One action per command
A command has one implementation, whether it comes from a button, menu, key, MIDI controller, command line or test. Anything worth doing on stage can be mapped to a key or controller, with the faders of the mixer and its switches too. A knob takes hold of a fader once it passes where the fader is, so touching one never makes the sound jump. One turn of a knob is one undo step. `Map` in the transport turns the stage into a list of targets: press one, then touch the pad or knob that should do it. What is mapped belongs to the project, and mapping is one undo step.

In the Launcher, press the body of a clip to select it, double-click to edit it and press the triangle to launch it. **Live** above the scenes makes the whole slot launch on one press. A scene and the launch button above the first clip still launch on one press. Edit and Map take precedence over Live. `Edit` opens a clip on one press, puts a new one in an empty slot, and shows how to add, rename and delete tracks and scenes.

Right-click, Control-click on the Mac, the menu key and Shift+F10 ask what can be done here. Keep a selection when the pointer is inside it. Otherwise target the object under the pointer. Opening or dismissing a menu never fires a clip or changes the song. Arrows and Home and End move among available actions. Return performs one, Escape returns focus. See [working with clips, notes and devices](proposals/gestures.md).

Drag the body of a Launcher clip to an empty slot to move it. Stop and Back to Arrangement are occupied. A slot with an action this version cannot read says **Unavailable**. Keep the action in the song. Leave the track’s device actions available. Do not offer a new clip or a drop there. If several sound files would reach this slot, refuse the whole drop before adding scenes or reading the files. The same move is available from the destination's actions after selecting a clip. Live leaves whole cells for launching. Drag an effect by its header. The line at the left or right of a device shows where it will land. An instrument or the boundary of a rack stops the move. One drop is one edit. Escape, an invalid target or a change to the song before release leaves the drag unapplied.

While a device is over the chain, keep its destination above the cards,
even when the edge of a card has scrolled out of sight. Say which device
will move, go in or be replaced, on which track and at which position.
Count a rack as one card. Inside it, name the layer and count its cards.
For an effect already in the chain, dropping on the browser button at
the end means the same as dropping after the last card. A change of
layer removes the old marker and position.
Lifting a device over its own place keeps it there. At a refused edge
say what cannot go there. Announce changes once per destination. Keep
the controls for moving a device with the keyboard.

In Edit an arrow beside a Launcher clip or scene places it at Start. A scene lasts through its longest clip. The Arrangement opens with the new placements selected. In the other direction, **New scene from clips** opens the Launcher at the new name. These are explicit edits. The transport keeps running. [Taking a phrase across](proposals/editing.md#between-the-launcher-and-arrangement) describes which clips stay linked.

A new name is kept by `Return` or by going on with anything else, and `Esc` drops it. Nothing can be left without a name. A song is called what its file is called.

### 12. The keyboard belongs to the music
- `Space` starts and stops the transport from anywhere except a text field.
- `⌘N` begins a new song, `⌘O` opens one, `⌘S` saves and `⌘Shift+S` saves as. A name that is still being typed is kept before a new song begins.
- `Esc` steps outward one level. After Return opens one clip, Escape in the piano roll goes back to that placement when no note is selected. While the roll has focus, Delete and the arrows leave the placement alone.
- In the piano roll, `⌘C` copies notes and `⌘X` cuts them. `⌘V` pastes at the note cursor. Notes from one clip go to the active clip. Notes from several go back to their own clips. All those clips must be open.
- On the lane buttons use arrows to choose and Return to reach the fader. Its arrows move one cent or one percentage point. Shift moves by a tenth. Alt moves by one stored step. Over the notes, `⌘↑` and `⌘↓` move the chosen value by five, or one with Shift.
- `⌘U` quantizes the selected notes. `⌘Shift+U` previews strength and swing. Use the arrows or drag. Shift makes strength move by 1% and swing by 5%. Return applies from a slider.
- In the Arrangement, `⌘C` copies clips and `⌘X` cuts them. `⌘V` pastes at Start on the original tracks. `⌘Shift+C` makes a new scene from the selection.
- With clips selected, `⌘E` splits at the start mark and `⌘L` loops the selection. `⌘Shift+D` makes the selection independent. `⌘Shift+J` crops each selected phrase to the part that plays. Alt and a horizontal arrow slip the contents. Add Shift to trim the start.
- `⌘Shift+F` opens Crossfade. Type a length or drag the slider. Shift and an arrow step by one frame. Return applies the change. Escape discards it.
- In the Arrangement, `⌘Shift+B` starts Bounce in place on the selected clips.
- `⌘F` opens Find sounds. In Search, Return moves to the first match. Up and Down choose a file. Return on a file auditions or stops it. Left and Right on the waveform move the start by one percent. Escape stops the audition and closes the list.
- `⌘T` opens Find transients. Arrows choose a hit. Shift and an arrow move by one frame. Return on the waveform trims the selected clips that cross it. Escape closes without making an edit.
- `⌘R` reverses sound. `⌘Shift+R` opens Edit sound. Pull the handles or type a fade in ms or frames. Shift and an arrow step by a frame. Return from a slider applies both fades, speed and direction together. Escape discards the draft.
- `⌘Shift+T` opens Slice sound. Arrows choose a mark. Shift and an arrow move it one frame. A adds one halfway to the next mark, Shift+A halfway to the previous one. Delete removes it. Plus and minus zoom. Return on the waveform makes the pieces and pads. Escape discards the draft.
- `⌘Shift+P` opens or closes Slice pads. Use `1234`, `QWER`, `ASDF` and `ZXCV` for its four rows. Square brackets change page, Shift and a bracket change bank. Space plays or stops. B hands back to the Arrangement.
- `⌘B` opens Beat anchors for the selected sound. On the waveform use Left and Right to move an anchor by one frame, and the square brackets to choose the previous or next anchor. Double-click between anchors, or press A to add one. Type a beat as a number or a fraction. On the waveform press P for Keep pitch. Turning it on from the keyboard selects the tuning in cents. Return from a valid field goes back to the waveform. Return from the waveform applies the draft. Escape discards it.
- On Speed type 50 to 200 percent, or a ratio like 3/2. Arrows step by 1% or by 0.01% with Shift. A click sets the value. A pull changes it from where it was. Hold Shift for a tenth of the movement. Double-click to return to the original speed.
- Arrows, `Delete` and `⌘D` go to whatever was touched last: notes or clips, never both.
- Keyboard or screen-reader focus brings the clip into view on both axes. Focus alone leaves the selection as it was.
- `Return` selects a focused note or clip. With `Shift` it toggles that item. On a selected clip, `Return` opens the selected sources together. Select All then takes their notes.
- `⌘4` switches pointer snapping on and off. The arrows keep the chosen step.
- `⌘D` puts what is selected in again right after itself, and selects that, so that pressing it again goes on.
  - How long notes are together is rounded up to the step that they snap to. If they would run into the next bar that way, and are all that there is in their bars, those whole bars come again. So a bar stays in time, even if its last note is over before the bar is.
  - If a clip has no room for them, it grows by whole bars or the last short bar, in one undo step with the notes. With sound, finish the last turn of the old clip too. This keeps the sound on its old cycle through every repeat. On the Arrangement the placement stays where it is and as long as it is.
- A focused plugin editor gets keys first. An unused Space controls the
  song even if the last thing touched here was Search devices. The same
  goes for scene keys 1 to 9, 0, A, B, L and M, and for switching views
  with ⌘1 and ⌘2. Keep the insertion point and any highlighted browser
  result. Typing in Search itself still edits the query. Never type into
  another field, choose a result or edit notes by way of a plugin. The
  editor keeps its other chords. No key press acts twice.
  In an action menu, only Space can reach the song. Leave the menu
  and its highlighted action in place. If a change closes the menu,
  ignore other shortcuts that arrived while it was open.
- Primary shortcuts use `⌘` on macOS and `Ctrl` on Windows and Linux.

### 13. Plugin editors are guests
Third-party editors are native windows that sit above our own drawing.

- Show them at the size they ask for. Scroll or center them. Never stretch, tint, round or animate them.
- Open our menus and popovers clear of them. On macOS an opaque popover can cover an editor, but its shadow is cut off at the editor's edge and a translucent one shows our background instead of the plugin. Windows and Linux are untested.
- For now every editor is a window of its own, called after its track and plugin. It floats over ours, leaves ours the active one, and gets out of the way while another program is active. `Esc` and `⌘W` close it. It never opens larger than the screen if the plugin can be smaller.
- Where inline isn't possible, use a separate window or plain generic controls. Generic controls are a finished surface, not an error state.

## Visual grammar

### 14. Color is signal
- What belongs to the program is gray. A track shows its color in full where it plays and dimmed where a clip waits. It loses its color when every route to the mix is closed. A track feeding a muted group keeps its color if a send still reaches the mix. The mix is white, or black on a light ground.
- The color belongs to the musician. New tracks get the one that the fewest have, and `Edit` offers the others at the top of the track.
- Color is never all there is. What plays, waits or is missing also has a shape, and every track its name.
- Red means recording or over, and nothing else. No track is offered a color that looks like it.
- Every color lives in one theme file, with light and dark both complete. No color literals in views. A song only has a hue, and the theme decides how light it has to be.

### 15. Only sound moves
Playheads, meters, clip progress and things under the pointer move. In Orbit, the default drawing, each mark around Play starts a beat. The point follows the same position as the clock and goes round once per bar. View switches are instant. Queued clips may blink on the beat, but nothing flashes more than three times a second, so above 180 BPM blink every other beat.

### 16. Accessibility is tested
- Every control has a role and a name that a screen reader can use. Tests find controls by that same name.
- Keep the written title. When track or scene names collide, the reader adds the kind and its position, as in “Stop Keys (track 2)”. If that is already a title, give that title its position too. Repeated clips on a track name their scene. If two slot names still sound the same, add both positions. If a track name and comma can also start another track's name, add the track number to each placement on both tracks. Keep literal control names available when numbering repeated knobs and switches. Return presses the focused Launcher cell.
- Text meets 4.5:1 contrast in both themes, and primary labels meet 7:1. Signals and other shapes meet 3:1. Unit tests enforce this against the theme file for all 360 hues, not only those we offer.
- Tracks beside each other can be told apart by people who lack any one of the three kinds of cones. A test looks at the colors the way they do.
- Whoever asks their system for more contrast gets it: 7:1 for everything that is written, and edges that can be seen.
- Launching, recording, mixing and editing all work without a mouse.

### 17. Native on each platform
Follow each system's menus, window controls, shortcuts and file wording. Use real physical sizes on high-density and mixed-density displays, which matters most for plugin editors.

## Checking the work

Look at rendered output, not just source. Check any visual change in both themes, on the 64-track project, with the transport running. `cargo run -p desktop --example stills -- --still crowd --theme light --settle --snap crowd.png --size 1400x700` draws one without opening a window.
