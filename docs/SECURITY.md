# Security Principles

These principles set the threat model: what we protect, what we trust, and what we deliberately leave alone. Read this before touching plugin hosting, project or audio file parsing, recording, the local control channel, networking, `unsafe` code, CI or packaging.

**Status, December 2026:** there is a first window, and CLAP and VST3 plugins run in processes of their own on macOS. Each rule below gets a test when the code it governs lands. So far that covers opening and reading songs (1 and 2, without archives or samples), plugins that crash, hang, are missing or are none (3), the audio thread (4), ears and speakers (5) for our own devices, saving, recording and recovery (6), inputs (7), and `unsafe` code (10).

## What we protect

Most of the damage a DAW does is accidental. A crash that eats a take is far more likely than an attack, so design for that first.

- **The work.** Takes, projects and saved plugin state.
- **The running performance.** A crash or a hang in front of an audience.
- **Ears and speakers.** A faulty device can put full-scale noise into headphones.
- **The user's machine and files**, against hostile projects, samples and presets.
- **Unreleased music and privacy.**

## What we trust

| Thing | Stance | What follows |
|---|---|---|
| The user and their OS account | Trusted | Don't defend files against someone who is already logged in. |
| Plugins the user installed | Trusted to run, not to behave | They are native code with the user's full permissions. Contain their crashes and hangs. Don't police what they do. |
| Projects, presets, samples and MIDI files | Untrusted | People swap these constantly. Parse defensively and never run code from them. |
| CLI and agent commands | Authenticated, then validated | The same checks as any command from the interface. |
| Web pages | Untrusted | This includes pages talking to `localhost`. |
| Dependencies and build pipeline | Verified | Pinned, reviewed and checked in CI. |

## What we deliberately don't do

These look like good security and would make a worse DAW. Don't add them.

- **No plugin vetting.** No signature requirement, allowlist, or consent prompt per plugin. Plenty of good plugins are unsigned.
- **No restricting plugins.** Don't block their file, network, USB or licensing access. Copy protection, sample libraries and preset browsers depend on it.
- **No "do you trust this project?" dialog.** People click through it, and it teaches them nothing.
- **No size limits on audio.** Multi-hour, multi-gigabyte recordings are normal. Bound what a file header can make us allocate, and stream the rest.
- **No encrypted projects, app password or lock screen.**
- **No macOS App Sandbox.** It can't host arbitrary plugins. Any process that loads plugins, the scanner included, turns off library validation in the hardened runtime. It gets the just-in-time or unsigned-memory exceptions only if real plugins prove to need them. Processes that never load a plugin get none of these.

### Risks we accept

- A malicious plugin can do anything the user can.
- A hostile project can feed crafted state to an installed plugin that has a parsing bug. Process isolation limits the crash. It doesn't make the plugin safe.
- A broken plugin can put out loud noise that is still a valid signal. We can't tell that from music, so we clamp at full scale and show it as an over. An optional safety limiter for stage use would be the user's to switch on.

## Invariants

### 1. Opening a project never runs code from it
- A project can name plugins. Only plugins already installed on this machine load, matched by format and ID. Projects carry no scripts, executable macros or binaries. Future racks may describe bounded mappings between controls. Nothing a song links to is downloaded automatically.
- Plugin state is opaque. Check its length, hand it only to the plugin that wrote it, and keep it byte for byte when that plugin is missing.
- A plugin that fails to load becomes a placeholder. The rest of the project opens.
- A lookup that finds no matching format and ID keeps the catalog
  revision from before the lookup. A scan that finishes before the
  device says Missing still wakes it. Check the same format and ID
  again and show Starting before opening the recovered plugin.

### 2. Parsing is bounded
- Check object keys before parsing any project, recovery copy or packed take fields. With arbitrary precision enabled, `serde_json` uses `$serde_json::private::Number` to pass a number through its reader. Refuse that exact field name even if escaped. The same text in a value is harmless. A refused file stays on disk.
- Check every size, count, offset and nesting depth from a file before allocating or indexing with it. Values that reach timing code go through checked types.
- A remembered sound hash belongs to the file that was read. Reuse it
  only at the same path, with the same file identity, length and time
  of modification. Compare the device and inode on Unix and the volume
  and file index on Windows. If the system cannot identify a file, read
  it again. A replacement can have the same length and timestamp.
- A [long sound](proposals/long-sounds.md) is read and hashed as a whole before it is played, and stays open. Parts of it are read again while it plays. Take one only if the size and the time of change of the file are still what they were when it was opened. Otherwise the sound is missing, and the song says so. Somebody who can set both back can change what is heard, and nothing else.
- Only the player chooses a folder for Find sounds. Remember it for
  this session only. Walk ordinary visible folders without following
  links or Windows reparse points. Inspect at most 65,536 entries,
  32 levels deep, with room for 8,192 WAV names and 8 MiB of paths.
  Say when the list is incomplete. Check the route from the chosen
  folder again on the worker before opening a result. This guards
  against a stale choice, not a local adversary swapping directories
  between system calls.
- Audition has its own reader and page pool. Allow one request in
  progress and one waiting. Check a sound as for Add before preparing
  a bounded excerpt. Keep at most the last verified view for another
  seek, checking its route, size, time of change and rate again. A
  cancelled answer cannot play. After hearing a file, adding it from
  that list requires a fresh check of the bytes and the same hash. A song cannot
  search this folder or use it to supply a missing file.
- An *On keys* draft replaces the browser's held audio. It can show
  the waveform without opening the output. Check the route and
  stamp again on every audition of the draft. Apply checks the
  selected file afresh even if the song knows the same audio.
  Cancelling, opening another song or refusing the edit cannot leave
  a new origin for the old song. Preserve a verified recording path
  over a second path to the same bytes. Only an explicit choice
  followed by Apply may supply those bytes for an unavailable sample.
  The song never receives the folder or the list.
- Extracting an archive never writes outside its destination. Cap the number of entries and the size of everything except audio, and stream audio to disk against the free space available. DAWproject files are zipped XML, so external entities stay off.
- Don't open a network path just because a project names it. On Windows, touching a stranger's `\\server\share` can send them the user's login hash. Show the sample as missing until the user relinks it, unless it sits in a library location they set up in settings.
- Fuzz the project, preset, MIDI and audio header parsers.
- A song only plays files from the `Sounds` folder beside it, by a plain name, and only if the hash is right. To find that out, no more of a file is read than it said it was long. So a song from a stranger can't have anything else on the computer read, copied or sent for over a network.
- Sound edits share the existing playback view at ordinary speed. Validate the file rate and the edit rate before division. Check the interval, fades and musical offset before admitting the cut. Report a damaged range and remove its cut. [Recover an edited cut as a whole](../crates/project/tests/windows.rs), including its file start and timing. Salvaging one field at a time used to discard an unreadable window and expose the whole recording. Recheck prepared bounds and the actual source length before reading a sample. A retiring voice has the same bounds.
- Validate [gain](proposals/gain.md) on both halves of a join. Only whole tenths from −600 to 60 are accepted. If a cut has an unreadable gain, including an explicit null, [leave out that cut](../crates/project/tests/windows/gain.rs). Dropping only the gain could restore a loud recording at its original level.
- [Beat anchors](timing.md#beat-anchors) belong to one file rate. Admit 2 to
  65,536 strictly increasing points with frames up to 2³² and beats from
  zero through 2²⁴ with denominators at most 65,536. Check the reading
  against its file, including both sides of a crossfade. Reject a separate
  fade clock without anchors or a negative elapsed or musical age on
  either side. Check their sums before admitting the cut. Keep broken maps
  and readings for repair. Never reinterpret their beats as frames.
  Prepare the original and the filter tables away from audio. Give the
  reader fixed-size motions, with a speed limit of eight original frames
  per output frame.
- Save only a fresh Capture number and the file's first output frame
  to compare recorded starts. No hardware identity. These optional
  numbers neither authorize a file nor address samples.
- For [Keep pitch](timing.md#keeping-the-pitch) validate the method,
  version, length, tuning and both tables before any cut can play. An
  invalid method or table keeps the map and its readings aside. Never
  fall back to a change of pitch. Check both source indexes and the
  overlap before each read. Reuse the verified originals. Limit the
  number of attacks and the search for a repeat, work away from audio
  and allow cancellation.
- A [sampler](proposals/sampler.md) prepares at most 2²⁰ original
  stereo frames per instrument, 2²³ across a song. Charge an
  instance even if it can share the samples. This bounds the sum
  of the octave buffers by twice that count plus 31 frames per
  instrument. Check the rate, range, path and original file identity
  before use. Reject an incomplete read. Keep at least a factor
  of 1,024 in headroom for the working samples at every octave,
  before filtering, gain, velocity and addition. Pages for long
  files and the filters for faster keys are prepared off the audio
  thread. A device with no valid selection cannot issue a disk read.

- A [rack file](ARCHITECTURE.md#rack-files) is untrusted. Use the
  song's file size and replacement rules. Only replace a rack we
  can read. Count at most 262,144 structural marks (open arrays,
  open objects, colons and commas) outside strings before building
  any part. Allow at most 1,024 devices. Reserve space for the
  enclosing song even in fields we don't know. At most 127 objects
  and arrays can enclose a value once it is on a track. Reject
  extra roots, track references, plugin numbers, duplicate ids and
  routes outside the family. No path in a rack names a plugin.
  The same catalog, process and state limits apply as for a song.
  A rack may carry only the selected frames, bounded as for a song.
  Check the encoded lengths against the frame counts before decoding,
  then check every frame for finite values, the hash, each reading
  and the filters for its direction.
  Refuse unreferenced samples, partial selections, ambiguous ids and
  unreadable sources. Never open or write a path supplied by a rack.
  Use fresh private filenames for recalled audio and publish them
  only with a successful edit. A failed edit leaves no files.
- A [slice bank](proposals/slicing.md) has at most 128 hits. Verify
  each length, every track and clip and at most one pair per track in
  each hit. Keep a broken bank and its bindings aside. Expand only the
  hit being played to the width of the mixer. Charge copied turns and
  fields to the edit budget. Check a fixed slice's end against its
  advance and the end of the recording. Keep an unreadable collection
  distinct from an unreadable member. Saving a single object where the
  list of maps or banks should be must never activate it or its bindings.
- A [speed change](proposals/varispeed.md#preparing-a-recording) may need the original at a different rate. Ask the file worker to verify it before use. Share the limit of 256 extra originals and 1 GiB including their indexes across previews, stages and exports using this library. Check the rate pair, ratio, level, actual length and filter width before playback. The fixed set of filter tables holds at most 47,906,712 bytes of coefficients. Neither limit bounds the whole process. A refused preview leaves the current sound alone.
- A crossfade can refer to one more file. Resolve both through the same library. Check each interval, the distance between origins and the incoming ramp. Drop the damaged cut on failure. The second reading cannot contain another crossfade. Charge both sets of extra fields when expanding or capturing a clip.
- If a take fails, preserve the last complete record and its files.
  New song edits can go in a separate, locked record in the same folder.
  Use the same byte limit, read-back and atomic replacement. Never
  attach a stale take to these edits or give that record a tape to
  retire. Keep signalling failure for the take. See [recovery after a
  refusal](proposals/takes.md#recovery-after-a-refusal).
- Only a failed size or read-back check on a finished take still in
  memory can mark its label as refused. Keep temporary storage errors
  retryable. Store the kind of refusal and, when known, a checkpoint
  number and timing. Never store an operating system error or a path
  there. This hint confers no right to a file. Validate any recovery
  the player selects as a separate record. Record a whole copy only after
  the finished take has been verified with the song. This describes the
  successful write and does not assert that the copy is still there.
  Ignore contradictory pass details when the file was refused.
- A take can repeat a short clip many times. When copying extra file fields into new clips, charge for the encoded bytes before reading them and each value after parsing, including the bytes of strings and numbers. All the sources share the project expansion limit. Failure leaves the take in memory and the previous recovery copy on disk.
- For [repeated notes](ARCHITECTURE.md#the-song-file), check every
  reference before expanding the first one. Require a unique source
  with an explicit array of 1 to 64 certain notes, without groups,
  carried draws or extra fields. Allow at most 65,536 copies and
  1,048,576 copied notes per project. Refuse missing, ambiguous or
  indirect sources. Only private checkpoints use copies. No reference
  opens a file. Ordinary extra fields still pay the full expansion cost.
- [Moving automation with clips](proposals/editing.md#automation-follows-clips) can multiply a short selection by many lanes. Keep one budget across the lanes. Charge for every interval, copied point, new endpoint and extra field before writing them.
- When a loop return changes how far into a file a cut plays, index early starts once per clip. Count each candidate inspected and each event in a new copy against a limit of 65,536 for that write. A long slip cannot multiply the work by the count of unrelated cuts.

Check the [rack layout](ARCHITECTURE.md#racks) before starting workers
or allocating paths. Nesting is implicit in a flat list. Stop at the
depth limit **before** descending. A missing parent never turns a
child into a device on the main signal path. Bound the number of note
paths, including the product of successive splits.

### 3. Plugins are contained for reliability
- Treat a returned editor key as a request for a specific shortcut.
  Only accept one character while that editor is open. The window
  accepts Space, unmodified scene and transport keys and the two view
  shortcuts listed in [Design](DESIGN.md#12-the-keyboard-belongs-to-the-music).
  Never replay a worker message as typing or a general window command.
  In particular, a plugin cannot start a new song, open or save files,
  undo, or make a choice on behalf of the focused control this way.
- Check the version of a plugin device before looking it up,
  assigning a worker or sending state. Even a recognised id in a
  newer description cannot ask for a worker. A plugin's running
  number is reserved and has no meaning in any file.
- A waiting or running host decides to leave under the same lock
  that Undo checks when taking back a device. If Undo comes first,
  keep that host. If the host leaves first, start a replacement and
  ignore late messages from the old instance. An engine that can
  still play the device keeps it alive. Only an unread final save
  sent before that host finished can follow the same assignment on
  Undo. Match its actual sender as well as the device number, format,
  plugin id, ports and rate. Forward no other messages.
- Scan plugins in a separate process, with a time limit, from the first version. One that crashes or hangs is quarantined, shown to the user, and can be retried.
- **Not settled:** in releases, plugins should run outside the main process, so a crash costs one device or a small group and never the song. In-process would be an option for small buffers. Measured on macOS, isolation adds no latency and costs a small share of a buffer, and editors can stay inline: see the proposal in [decision 0002](decisions/0002-plugin-isolation.md). Until it is settled we run every plugin in a process of its own, and nothing else.
- If audio work has been stuck for more than three seconds, check
  the worker's exit status without waiting. A confirmed exit counts
  as a crash even if the control channel still looks open. Without
  evidence of exit report a hang. A reason already reported by the
  worker still comes first. Only the thread watching the plugin does
  this check.
- One that stops comes back once by itself, set up as it last was. If it stops again within a minute, it waits for somebody to say so. An effect that doesn't run lets the sound through.
- What a plugin says of itself is a stranger's text. Names and values are cut to one short line without control characters, and a song can only turn settings that the plugin has said it has, no further than it has said they go.
- Nothing waits on a plugin forever. One gets a minute to start, whether it hangs or its process never listens. A folder of plugins that says nothing for half a minute, such as one on a computer that is gone, is left out and named among those that could not be used. Saving a song gives all of them half a second together, then uses the last known state and says so. Saving a rack gives just its running plugins the same half second. If any of those fail to answer, leave the rack file alone. Preserve the stored state of missing plugins. A plugin that had a state and says that it can't give one now counts as one that doesn't answer. Only one that never had any is taken at its word that there is nothing to save.

A VST3 controller can [report that setting numbers changed](https://raw.githubusercontent.com/steinbergmedia/vst3_pluginterfaces/v3.8.0_build_66/vst/ivsteditcontroller.h)
when it reads older state. The same number can now address a different
setting. Restore between blocks. Remember that report until this instance
ends. Refuse further work, including turns waiting in the window.
[Tests](../crates/plugin-worker/src/vst3/remap.rs) use a controller
that moves gain from 7 to 17 and keeps 7 for another use. A plugin
that changes the meaning of a number without telling us can still
receive the wrong value.

[Shared audio slots](../crates/plugins/src/link.rs) fit 4,096 events
and 384 repairs. Refuse the whole request beyond that. The host
and worker must agree on the size before opening shared memory.
Changing the size changes the [load message](../crates/plugins/src/talk.rs).
Tested both directions with the previous message. The third
load message adds at most 128 editor events to each reply.
The host bounds the count itself. An unknown kind, invalid
time, impossible setting or nonfinite value cannot turn a
control. Never infer permission to automate from the event.

[Note events](decisions/0008-plugin-notes.md) can expand inside the
worker. Reserve room for all replacement releases and expressions
before playing. Never reuse a native CLAP note number until reset.
If an input disappears or drops its dialect while a key is down,
refuse to restart that instance. Otherwise its release could reach
another port or never arrive.

A restore must not lose a release while the processor is away.
The host can set one bit above the last ticket only when the
worker has finished that block. Sending work competes for that
same ticket with one atomic operation. If a restore wins, the
callback refuses the block before publishing it. Keep refusing
until the answer arrives, even after a timeout. Tested
[across wrap](../crates/plugins/src/link/tests.rs) and with
[two late answers](../crates/plugins/src/plugin.rs).

### 4. The audio thread accepts only prepared work
Everything crossing onto it is validated, bounded and allocated beforehand. A full queue is refused or counted, never grown. Always keep room for note-offs and reset, so an overload can't leave a note stuck.

[Edited engines, stages and incoming sound](decisions/0004-audio-handover.md) travel in fixed rings. Each end has one owner. A callback can keep playing while a writer is paused. A stage that cannot go back to its owner stays alive until there is room. The owner frees retired stages outside the callback.

The [written note history](timing.md#which-keys-a-new-instrument-hears)
lives on the control thread. Bound it by count as well as time. A
whole frame goes together. Keep the release of a held finger with
the take. Warming up cannot change an earlier message.

A local processor holds the only copy of its history. A live engine
[keeps that processor on the callback thread](decisions/0007-live-processors.md).
Only an offline render can wait for a helper to return it.

When an edit keeps a device, the two engines share its state. The
callback tries once to take a [prepared pointer](decisions/0004-audio-handover.md#one-device-in-two-engines).
If the new history is still being prepared it keeps using the old one.
The editor frees retired histories. The build rejects a target where
that exchange needs a lock.

### 5. Protect ears and speakers
- Keep a bus marked as control voltage out of the sound path. Refuse that configuration before activating a main input or output and never offer a marked auxiliary as audio. Validate each selected bus after loading state. Turn off unused sidechains where the plugin allows it. Give them real silence even if turned off.
- The fourth load message covers [additional pairs](proposals/ports.md). Reject more than 64 ports in either direction, more than 64 channels on a port, duplicate numbers in one direction, a partial layout and an inconsistent reply. At most eight extra pairs travel each way. Reject an incompatible restart instead of using stale indices. Check the whole song for cycles and for the limit of 64 additional connections before starting a graph. Count routes even when the plugin is missing. A damaged assignment cannot promote a second one. Do not trust a saved name or position to identify a control voltage bus as audio.
- An automation lane can turn only a declared setting that accepts automation. Check that in the worker too, even if the number came from a song. Keep a lane that cannot be played.
- Give each plugin empty output buffers for the requested span. [Tested with CLAP](../crates/plugin-worker/tests/plugin.rs) after a processor left one side unwritten.
- Check each device's output for NaN and infinity. In playback, silence that device before the bad values reach anything downstream, report it, and reset it before bringing it back. An export stops and names the device and position, so silence never ends up in a finished file unnoticed. The same goes for a plugin that says that it failed.
- Crashes, device changes and graph swaps end in a fade or silence, never noise. The app never raises output level by itself, and no volume goes above +6 dB, whether it is pulled, typed or read from a file.
- The full-scale clamp sits at the hardware output only. It never touches exports or the mix. Loud is not a fault.
- A microphone can hear its own monitor through the speakers. A loud, sustained tone on either side prompts a short fade to silence. If the level falls by more than 6 dB while the monitor is silent, keep it off and say why. The guard only affects monitoring. It can miss feedback, especially with long echoes. Use headphones.

### 6. Recording and saving are durable
- Export and Bounce ask for fresh plugin state for their own render. Never treat that answer as saved state or consume a pending change from the plugin's editor.
- Record through bounded buffers to an independent writer with a recovery journal. When the disk fills, warn early, stop cleanly and keep what was captured.
- What a microphone hears is nobody else's business. A recording can only be read by its user, under a name that nobody can put something else in the way of. It is [kept until the player discards its take](proposals/takes.md) or closes the song that has it, and the program shows how much is kept. Undo of a Capture discards nothing. It is never deleted while it is the last copy of something in the song.
- Aim to keep unsaved work within half a second. The keeper groups edits for 300 ms. The show sends a take after each four quarter notes of progress. Both can take longer to reach disk. Report write failures. Keep recovery files private. Publish a captured song before removing the raw tape or an earlier WAV. A missing recording stays in the take for another try. A live Capture can be undone. Keep earlier tapes from the same run until its final take is known.
- Set up recovery before the first recording. If the studio attaches
  or replaces a vault later, both the current performance and later
  runs send their checkpoints there. Pass the new destination on the
  existing show channel. The audio callback has no part in the change.
  Leave earlier records intact.
- Switching on recovery must not remove a temporary recording folder
  in use. Keep existing tapes, timing files and original waves by their
  original private paths. Write new files beside the recovery record.
  Only a directory created here for this session can become an earlier
  recording folder. Never infer permission to delete a file from a path
  found in a recovery record.
- Restore one record into a fresh studio, before attaching a keeper.
  Reject a second attempt before reading the record. It must never
  change which song a running keeper writes, even if the incoming
  record is damaged. Return a refused in-memory copy to the caller.
  Attaching a keeper later still protects the current song.
- Two recovery records in one folder can name the same recording,
  even after restarting. Before retiring a private WAV, tape with its
  timing file, or take, exclude files still named by another record.
  Include records in use. On a read error or unknown record, leave
  the files alone. Inspect references on the recovery worker only
  when there are files to retire. Never take a name from another
  record as a request to delete it. Warn in Problems when cleanup
  is unsafe or fails. Retry only with names this session already
  owned. A later session cannot infer ownership from old paths.
- A loop owns every recording of that run, even when the list of
  [passes](proposals/takes.md#passes-of-a-loop) fills up or the
  worker fails. On recovery, the checkpoint of a run owns every
  tape without a separate take, as well as those in its clips.
- An unreadable chance, shared draw or draw carried by Crop
  silences that note. An
  unreadable placement seed or overflowing turn leaves its placement
  out. Name each repair. Removing just the field would make the
  missing note certain or change an entire phrase. A chance never
  selects a file or supplies a size. Bound the work even on a miss,
  including previous versions of a clip being captured.
- A group of take lanes can name only clips and sounds already in
  this song. Validate ranges, pass numbers, cut boundaries and the
  clock shared by microphones before editing them together. Check
  the product of picks and members before expanding. An unreadable
  group stays inactive. Its file references are ids, never paths.
- A waiting take can use a WAV made for an earlier clip, even after
  that clip has been undone. List the private files it can still need
  by content hash with the take. These references can only prevent
  deletion. They supply neither paths nor permission to remove a file.
  On closing, release an unused private WAV only when the last such
  take leaves. Keep the previous record and its files on a failed write.
- A capture in the recovery record names the sounds it made by id.
  A matching file hash alone cannot allow a tape to be removed. If
  that entry cannot be read, keep the tape and offer the take again.
  Verify the WAV against the song on a worker before closing.
  Neither a cached date and length nor a timeout can authorize deletion.
- When two inputs share a recorded bar, keep each tape until the captured song has its file. The second input's lead-in must never overwrite the first. When making a WAV, bound the required part by the next cut and by the end of the recording in the clip.
- Validate the complete recovery record before replacing the previous copy. Each project in it has the same JSON nesting limit as a standalone song. Reject repeated keys in the wrapper. Leave an existing damaged record on disk if it cannot be read.
- At startup skip records in use. Read one record at a time until
  one passes the existing recovery checks. Only that song may start
  devices. Keep unreadable records intact. Discard the selected
  record only after its replacement has been kept. Its own keeper
  holds the original lock through failed writes. A known song with
  nothing left to keep, after Save, also releases it. A write before
  the song arrives, a song kept without a take or its pass labels,
  and a different keeper's success do not. Check the original bytes
  before retiring the record, ahead of its private media. Read only
  a regular file within the record limit. If it changed, cannot be
  read or cannot be removed, keep the lock, report the problem and
  retry on an explicit write. Treat an absent record as retired.
  A link to identical bytes cannot authorize deletion. A local
  process could still replace the file between the check and removal.
- If an older take file has already gone, keep its label and report
  the failure. A replacement that names that same file in the same
  folder keeps everything the original knew. It can retire the
  record. A failed copy into another folder or an unwritten take
  held in memory cannot. If the complete write fails, avoid a newer
  song-only copy hiding the take on restart. Only skip that fallback
  while the restored song is unchanged and its source still matches.
- If a take overlaps a later edit, keep the current song, the newest take and the alternative for Undo in one private record. Older takes have private files of their own beside it, each with the song that it was played on. So has one with the passes of a loop, which are in that file. Check the song that a pass gives like any other before using it. If the passes don't fit or can't be read again, keep the take without them. A record names such a file by the take's id only, never by a path. Check each like a record. Check their track, control and source identities. Only the take can append clips. The take and the alternative must agree on the ids of tracks and controls. For a [removal](proposals/recording.md#removing-a-track-or-device), the current song can omit ids only if at least one missing line changed in the take. It cannot introduce another id. Each part must fit the project limits and the whole record must fit the existing size limit. Open only the current song.
- A [refused take](proposals/recording.md#when-capture-cannot-write-the-take) cannot stand in for an empty one. Keep its tapes and the previous usable record. After a failed Stop, give later work a separate record and keep the earlier one locked until this session ends.
- A normal Save checks the contents of the existing song against
  the version this window opened or last wrote. A different or
  absent file must stop Save before replacing either it or the
  backup. Dates and lengths cannot establish a match. Save As is
  an explicit destination choice and still checks file type and
  readability. This protects against an intervening completed save.
  Another process can still race the check and the rename.
- On recovery a missing, unreadable, unknown or changed original
  leaves an editable copy. Keep the old location for its sounds.
  Treat a missing or invalid revision in a recovery record as unknown.
- Save to a temporary file, flush it, then rename it into place and keep the previous version. Never write over a project that is unreadable or from another version, and never over a sound file, whatever is in it. A recovery record or a take of another version stays on the disk and isn't opened. Until the [first release](ARCHITECTURE.md) only the newest version of the format opens.

- Bounce in place uses a worker like export, with one output open
  for writing at a time. Refuse missing sources and failed devices.
  Create fresh recordings in the same place as a take. Read and
  check them before changing the song. A failed, stopped or stale
  job may remove only files it created. Save collects the recordings
  like other takes.

### 7. Inputs open when asked
Open an audio input only once the user picks an input device, and ask for microphone permission then, not at launch. A live input is always visible. Which one a track listens to is forgotten when the program ends, and isn't written into the song. Monitoring is a second choice and starts off. Turning it on never selects or opens an input. Changing or losing the input switches it off. The last second of input is held in memory for live playback. Turning the monitor off leaves any recording alone.

A change of buffer or audio output reopens only the inputs that are already selected. Keep the sound card open until the recorder finishes its last writes. Fade out before switching. Only a supported frame count and one output, by its id, name and channel, can be kept on this computer. Each has a small file of its own, and one that doesn't read back exactly counts as none. A song has no say in either.

When the chosen output goes away, stop. Sound never moves to another one in the middle of a song. The next start uses the system output and names the one that is missing. If the rate changes and a running plugin cannot supply its settings, keep the original workers. Leave the stream closed if the original rate is unavailable. Another explicit start can try again. All other channels of an output stay silent.

### 8. The local control channel is private
- It is off until the user turns it on. Use a Unix socket or named pipe that only this user can open.
- Use TCP only for the browser client. Bind to `127.0.0.1`, require a per-session token, and check `Origin` and `Host` so a web page can't drive the app.
- Commands reach one open project. None of them runs a shell or installs a plugin. They read files only from the project, the user's library locations, or a path the user picked, dropped or typed. Each request that edits the project is one undo step.
- Track names, clip notes and other project text are data. An agent reading them must not treat them as instructions.

### 9. The network is optional
- No telemetry, and no network code in the model, timing or engine packages.
- Crash reports and logs stay on the machine. They can contain file paths, plugin license data and fragments of audio, so tell the user before they share one.
- There is no updater yet. When there is, it verifies signature and digest, refuses downgrades, and never installs while a project is open.

### 10. `unsafe` stays at the edges
- The libraries use `#![forbid(unsafe_code)]` except for host and plugin code. So does the engine, but not the graph library that it is built on.
- The [Rust checks](decisions/0005-rust-checks.md) forbid unsafe code from the command line when checking our shipping libraries and programs outside those edges. Clippy checks for safety comments at the operations themselves. Test executables can install their own counting allocators.
- Plugin and OS calls live in the host package and the two plugin packages, with a `SAFETY` comment on every block. Rust panics and C++ exceptions never cross the boundary.

### 11. Supply chain
- Commit `Cargo.lock`, run `cargo deny` for advisories and licenses, wait seven days before taking a new crate release, and pin CI actions by commit SHA.
- Commit `uv.lock` for the [Python checks](decisions/0006-python-checks.md). Use wheels only. Compare all solver wheel hashes with `proofs/requirements.txt` before installing. The timing job still installs from that reviewed file directly.
- Take code only under a license we have checked. Keep the project under MIT. Do not copy code from GPL projects we study.
- Sign and notarize before the first public build. Before that, builds are for us.

### 12. Nobody loosens the evidence
Timing fixtures, proofs, solver output checks and numeric tolerances are protected files. A change that relaxes one needs the owner's review and its own commit. Never relax one to make a failing check pass, and never delete a test that guards a rule in this document.

Macro routes belong to their rack. Resolve every reachable address
before handing over the graph. Count indirect destinations against
the [same limits](timing.md#one-macro-several-clocks). Reject non-finite
numbers and pushes outside ±1,000,000 target units. This covers
the full travel of every built-in knob and leaves room to add all
allowed pushes without overflow. Do not interpret a numerical plugin
parameter as a built-in control. An absent target does nothing.
