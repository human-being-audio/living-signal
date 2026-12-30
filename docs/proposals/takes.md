# Keeping every take

**Status: decided on 26 December 2026. [Steps 1 to 3](#what-is-built) are built, and so is step 5, [the list in the window](#the-list-in-the-window), with [the passes of a loop](#passes-in-the-list).** It is the first piece of the [order of work](../GOALS.md#order-of-work). It changed a rule in [Security](../SECURITY.md#6-recording-and-saving-are-durable).

## What happened before

[Recording](recording.md) promises that nobody has to decide beforehand that this is the take. Afterwards there is only one chance to decide.

- The studio held one uncaptured take. When a later run stopped with a take of its own, that one replaced it. The tapes that only the earlier take used were then deleted. The first two steps below ended this.
- While an input listens, every run that hears it makes a take. Playing the song back to hear how it went was enough to replace what was sung.
- In a loop, Capture gave the last completed pass with changes, and nobody could get at the others. [Each can be captured now](#passes-of-a-loop).
- Lost frames become silence in the tape. The program says how long that is and in how many places. [The tape keeps where they were](recording.md#where-something-is-missing), and [the take and the clip show it](#where-a-recording-lost-sound).

This followed the old rule in Security that a recording is deleted once no take needs it. The rule was about privacy. A take stopped counting as soon as there was a newer one, which was too narrow.

## What should happen

A take is kept until the player discards it.

- **After Stop,** the take joins a list, newest first. `Capture` still means the newest one, so nothing changes for somebody who never opens the list.
- **The list** says when each take was played, how long it is, which tracks it has and how much disk it uses. A take can be captured or discarded from there. Capturing an older one is one undo step, like now.
- **Passes** of a loop stand under their take. Any of them can be captured.
- **A run without a recording,** with only keys and launches, is kept too. It has no tapes.
- **Discard** can be undone until the song is closed. Then the tapes go.
- **Opening another song** no longer has to wait for Capture. The takes stay with the song that they were played on. [Only the older ones do so far](#what-is-built).
- **Lost frames** are marked with their place and length on the take, and on the clip that is captured from it.

Nothing guesses which takes are worth keeping. A quiet recording can be the one that matters.

## Disk and privacy

A tape of one channel takes about 11.5 MB a minute at 48 kHz with 32-bit samples. Four hours with one microphone listening are about 2.8 GB. This is arithmetic, not a measurement.

- Show the total beside the list. Discarding all takes of a song is one command.
- The warnings for a nearly full disk stay as they are. Never delete a take to make room.
- Tapes stay readable by their user only, in the same private folder, and never go into the song or an export.

[Security](../SECURITY.md#6-recording-and-saving-are-durable) used to say that a recording is deleted once no take needs it. Now it is kept until the player discards its take.

**Starting recovery later (LIV-155).** The desktop sets it up on
startup. A studio without a vault can already have a recording in
progress or a private wave made by Capture. When a vault arrives,
leave those files in place. Moving an open tape can separate its
timing file from its samples or break the next read by the recorder.
Subsequent recordings use the new folder. If another record takes
over, keep even an empty original directory until the studio closes.
A recorder can already have a name there and still be about to
create the file. The second record cannot retire it.
If recovery was never set
up, the temporary folder still goes when the session ends.

There is no copy across disks. Keep the original path available
until the song and its sounds have been saved. Clearing temporary
storage can still remove those earlier files. Some private files can
outlive the record that used them. A later session must not treat a
path in a record as authority to remove the file.

**Two records in one folder (LIV-159).** A second session can
use a recording still named by the first. After replacing its own
record the keeper checks the names in the other records, even ones
held open. Only the private files it was already about to remove can
be removed. It skips their songs and does not follow any of their
paths. If a record cannot be checked it leaves the files behind.
This protects references within one recovery folder. It does not
search other disks or folders.

**When Discard cannot finish (LIV-161).** Check for an unreadable
neighbour on Discard while Undo still keeps the actual files. Report
the risk in Problems. Check again at removal. The keeper can retry
the same private names when asked to settle and on close. If a
record cannot be read on the next start, say that private files
may have stayed behind. A subsequent session has no list of
leftovers to erase. Keep the recovery folder for manual review.
Do not guess from a name inside a damaged record.

**Measured** on a Mac in an optimised test build. Checking the
references in one 9,901,775-byte record took a median of 32 ms
over nine tries. This was the 64-track, 870-bar set below, with
one source per track. The worker reads one record at a time under
the [usual file bound](../SECURITY.md). The cost grows with the
total size of the other records. An ordinary checkpoint with no
files to retire skips the folder check entirely.

## The decision

| | For | Against |
|---|---|---|
| **Until discarded** (chosen) | No recording is lost without somebody asking for it | Private recordings pile up until somebody clears them |
| **Until the song is closed** | Clears itself | Loses the take of somebody who quits tired and wants it tomorrow |
| **The last few takes** | A fixed size | Loses the earliest one, often the best, with nobody asking |

## What is built

`Studio::takes` gives the list for a window to draw, newest first. Each take has an id that never changes, when and for how long the song was played for it, its length in the song in beats and in time, its tracks and the disk space that it and its tapes use. The total counts a shared tape once, and what was discarded until its files are gone. `CaptureTake` and `DiscardTake` name a take by its id. `DiscardTakes` discards them all in one step.

**`Capture` means the last run only.** Once its take is captured or discarded, or if it failed, Capture doesn't move on to an older one. That one was never asked for.

**Each take keeps the version of the song that it was played on.** Later edits don't change it. Capturing it follows the rules for [edits after Stop](recording.md#edits-after-stop). If it doesn't fit any more, the program says why, the take stays, and Undo leads to a version that it fits.

**A captured take leaves the list while the song has it.** Undo of that Capture puts the same take back, with its id, and Redo takes it out again. If its run was the last one, `Capture` means it again. Deleting the recording from the clip puts the take back too, because nobody has discarded it. A clip that is only taken off the Arrangement, or whose track is deleted, is still in the song with its recording. That doesn't put the take back.

This used to lose recordings. The tape went as soon as the take was captured, and Undo left the only copy to Redo. The next edit, or closing the song, then removed it.

**The tapes of a captured take stay until its song is closed** with the clip in it. The file that Capture makes can't stand in for them. It has only the part that the clip needs, at the rate of the song, and Undo can ask for a take that is then captured into another version of the song.

Until then the recording is on disk twice. Measured on 26 December 2026 in the rehearsal: a minute on a stereo track at 48 kHz left 23.0 MB after Stop, and 46.5 MB after Capture until the song was closed. The total of `Studio::takes` counts the tape all that time. The file beside it goes when a copy of it is saved with the song.

**After a crash** a captured take is still known. The record names it, with the ids of its recorded sounds and its clips.
For each take or pass, every recorded sound must still be used in a
clip, including either side of a fade. An import can share a file
byte for byte without being that recording. Sharing a file never
transfers ownership of a take. If the record of a capture is
unreadable, offer the take again. So if somebody undoes what was recovered, and the saved song doesn't have the clip, the take is in the list again. For this the record stays after Save as long as a captured take has tapes, until the song is closed. By reading, a program from before this shows such a take as one that waits. Nobody has tried it.

**Before closing a song with captured recordings**, a file worker
reads the WAVs again. Reusing a check from the start of the session
could retire the only intact tape if a file changed with its length
and time unaltered. Wait up to three seconds on exit and a quarter
of a second when changing songs. If the check fails or runs out of
time, keep the take. A slow disk can leave an extra copy. At recovery
the library also offers the take again if a file is missing or changed.
[Test both](../../crates/studio/tests/recording/undone.rs).

**A live Capture** has no take of its own. The run hands back all that it played, at Stop, whatever was captured on the way, so Undo of it loses nothing.

**If a later run has heard the clip,** capturing that run brings the clip along, even after Undo has taken it out. The earlier take stays in the list then. The same goes for undoing
an import. Use the file and beat map that went with the take, even
for the fading side of a join. Restoring one sound cannot bring back
a whole undone scene or other unused sounds. If either side cannot be
reconstructed leave the song and take alone.

**A take can borrow a private WAV.** Sing a verse, Capture it, then
record the chorus and undo the verse. The second take can still need
the first WAV. List private WAVs from its version of the song by hash
under `borrowed` in its recovery label. Keep these for the whole run,
including passes other than the default. This lets Close check for users
without reading every take. A WAV made by Capture of this very take
was never in its original song. As before, Undo can leave that one to
the tape if no other take uses it.

**A finished take can have a file of its own**, `<id>.take`, beside the recovery record. It holds the song the take was played on and the song with the take in it. The writer can finish the file again when the [passes](#passes-of-a-loop) are there. The record names these files. The newest uncaptured take can stay in the record itself if it still fits the song and has no passes. The record can also hold the performance in progress. The files are written before the record that names them, and removed after one that no longer does.

Measured on 26 December 2026 with `cargo run --release -p project --example takes` on an Apple computer. The song has 64 tracks with 512 clips. Each take is ten minutes long, with 6,000 notes and 109 placements on every track.

| Takes | Record | Time to write it, median of 9 | Files, written once |
|---:|---:|---:|---:|
| 0 | 0.39 MB | 11 ms | |
| 1 | 1.68 MB | 32 ms | |
| 20 | 1.72 MB | 32 ms | 32 MB in 0.6 s |
| 100 | 1.89 MB | 33 ms | 166 MB in 3.1 s |

With 100 such takes, writing all of them again every few beats would take about three seconds each time.

**A tape ends when the next run begins.** It used to go on for up to two seconds after Stop, and heard the first of the next run. The older take then got that sound in place of its own.

**How long the song was played** is counted in frames of sound from Play to Stop, less what the devices keep back at the start. Each time round a loop counts. It is a field of its own in the label of a take and in the record, `ran`, in milliseconds. Also a run that nobody stopped has it, up to the last record, unless a Capture has written that one. The time of the file then stands for when it was played.

**One version.** The record and the files of takes have the version of the song format, and only the newest opens. One of another version stays on the disk, and nothing is written over it.

**Opening another song** still waits for the newest take, unless Undo has brought that one back or one of its passes was captured. Whoever does that was asked about it once. Such a take and older ones stay in the recovery record of their own song, like a [failed one](recording.md#when-capture-cannot-write-the-take). They are there when that record is opened in a later start. Opening the same song file doesn't bring them back yet, and the window opens only the newest record at the start. Without a recovery record, Open refuses until they are captured or discarded. Only a take without a recording, brought back by Undo, doesn't hold it up then and is gone.

**If a take can't be written at all**, because nobody could read it back, the rules for a failed take hold while it is the newest. Once there is a newer one, it is left out of the record and named, so that later work is kept. The copy from before it and its tapes stay.

**Tested** in `studio/tests/recording/takes.rs`, `ran.rs`, `undone.rs` and `passes.rs`, `studio/src/keeper/checks.rs`, and `takes.rs` and `passes.rs` in `project/tests`, with the rehearsal in place of a sound card. "Killed" means that a copy of the folder, taken without closing anything, is opened by a new studio. A watcher also reads the record over and over while takes come and go. Nothing has tested a real kill, a loss of power, a disk that is really full or a real microphone.

If the program stops between a take file and the record that names it, or between a record and removing a file, a take file can stay behind that nothing names. The same is true of tapes.

### Passes of a loop

If the song looped, `Uncaptured::passes` lists what each pass has changed, the newest first. For each it says how long that is in the song, for how long the song was played, on which tracks, whether the song came to its end, whether Capture means this one, and whether the song has it. `Command::CapturePass` writes one into the Arrangement by the id of the take and the number of the pass. It is exact to the sample if the loop is a whole number of frames. Otherwise each pass begins on the first frame at or after its beat, so that a sound that was heard on from an earlier pass can be one frame off. The first pass of a run is 0. Both stay the same after a restart, and nothing in the song format has changed for this.

`Capture` and `CaptureTake` mean what they did: the last whole pass with changes, or the one under way if there is none. The take then leaves the list with all of its passes, until Undo.

The proposal left a few things open. Each time this is the smaller choice, and the owner can still decide otherwise:

- **Capturing one pass leaves the take in the list,** because nobody has said anything about the others. It goes when it is discarded or captured as a whole, and its tapes stay on disk until then. It no longer holds up opening another song.
- **One pass doesn't replace another.** If two change the same place, the second is refused like any take that overlaps a later edit. Undo the first, and the other fits.
- **The last pass is offered too,** although it stops wherever the song did.
- **Equal passes are all listed.** A pass that changes nothing in the song is not.
- **After hours of a short loop** only the newest passes can be captured one by one. Their notes, cuts, clips, sounds, placements, steps, names and unknown fields count, as they do when an edit copies a clip, and all passes of a run together can have 262,144 of those. The program says how many passes that leaves. The take itself and its tapes are always complete.

The studio cuts the run into passes after Stop, beside everything else, so the take is there first. Closing or opening a song waits for that. The file of the take then gets, for each pass, only what it changes. The table is for a one-bar loop with two inputs over 100 placements on every track, on an Apple computer on 26 December 2026. Each number was measured once, in a release build. The last row reached the limit.

| Tracks | Launched | Passes | To cut | In the record | In the file |
|---:|---|---:|---:|---:|---:|
| 2 | none | 128 | 15 ms | 17 kB | 0.26 MB |
| 2 | none | 2,048 | 174 ms | 0.28 MB | 4.2 MB |
| 64 | none | 512 | 465 ms | 70 kB | 1.0 MB |
| 64 | all | 512 | 767 ms | 1.1 MB | 5.4 MB |
| 64 | all | 2,048, and 1,110 stay | 1.9 s | 2.3 MB | 12 MB |

**Passes never cost the take.** If they would make its file too large, or nobody could read them again, the take is written without them. If the list of passes makes the recovery record too large, the record is written without that list. The program says so for as long as the take waits. Until it is closed every pass can still be captured, and after that only the take. A full disk or a missing folder is another matter: then nothing is given up, and the next save tries again.

The take owns its recordings before the cutting begins. On a
restart during the run, the recording paths that belong to no
other take go with the checkpoint. [Changing inputs](../../crates/studio/tests/recording/passes.rs)
and shortening the list must leave the first tape intact.

**What is still missing.** If the program is killed while the song loops, the last whole pass comes back as before, and the others are only on the tape. The same is true between Stop and the end of the cutting. By reading, a program from before this shows such a take without its passes and leaves its file alone.

**Tested** with a voice that never repeats itself, sung into three passes and a part of the fourth. Each was captured and compared bit for bit with what the test had sung: at once, after closing with one of them in the song, after a kill, once a newer take was there, and with a track that was removed during the run. Tests with a small limit for the size of a file keep a take without its passes, open it again and capture it.

### The list in the window

`2 older` under `Capture` tells that older takes wait, and opens the list. [Design](../DESIGN.md#10-undo-instead-of-asking) says what is in it. `Takes` in the project menu opens it as well, also when there are none. `Capture` stays where it was and does what it did.

- **While a song is played by hand,** `Capture` means that run, so the last one counts as older.
- **One capture at a time.** While the files of a take are made, its row says `Capturing`. Until they are there, no other take can be captured, and that one can't be discarded.
- **The list asks the disk** when something has changed, and once a second while it is open. Measure each take file, recording and file of moments once per refresh. Use that size for both the rows and the total. If a take file arrives after the list looked for it, both count it on the next refresh.
- **The newest take without a recording has no size.** It is in the record of the song, and `Studio::takes` counts files only.
- **How long a take is** means how long the song was played for it. What it changes in the song can be much more: a scene that is launched over an Arrangement replaces the rest of that. In the example jam, two seconds of playing change 2:56. If the program was gone right after a Capture, nobody knows how long the run was, because the record of that moment has the take and no time. Its row says nothing then: the other length in the same place would mean something else.
- **200 takes are drawn at most.** The line after them says how many more there are. Measured once on 26 December 2026, in a release build on an Apple computer that was building something else too: a frame of the example jam took 4 to 9 ms with 200 of them, and 1 to 4 ms with the list closed. The crowded song without the list took 10 ms.

**Tested** in `desktop/tests/window/takes.rs` and `takes/coming.rs` with the rehearsal: no take, one, three and 203, long track names, the smallest window, playing, capturing, a take that no longer fits or stops fitting on its way, one that doesn't know how long it was, Undo and Redo, and the keyboard. Sizes are compared with those of the files. What a screen reader is told comes from the same tests. Nobody has used the list with a real screen reader, or for a take from a real microphone.

### Passes in the list

A take that went round a loop says how many passes it has, and that unfolds them. [Design](../DESIGN.md#10-undo-instead-of-asking) says what is in them.

- **Only the rows near those that can be seen are built,** so a screen reader finds only those, with their place among all: 3 of 2,046. The keyboard reaches every one, and focus stays on a row that was scrolled away.
- **How long a pass is** means how long the song was played for it, as for the take. Over an Arrangement each pass of a launched scene also changes the rest of the song.
- **Equal passes** are all in the song as soon as one is, if somebody presses `Capture` for them too. The song doesn't change then, and one Undo takes them all out.
- **A pass that waits for its files** says `Capturing`. Its take doesn't, because it stays.

Measured on 26 December 2026, in a release build on an Apple computer that was building other things too (a load of 50 to 64). The example jam with 2,046 passes: the middle frame took 0.3 ms with the list closed and 0.7 to 0.8 ms with the passes unfolded, at either end of them. The crowded song, 64 tracks and 1,560 passes: 16 ms closed and 22 to 27 ms unfolded, and the slowest twentieth took 24 ms closed and 41 to 53 ms unfolded. Asking for the takes, once a second, took 0.1 ms and 2 to 7 ms. How it does on a computer with nothing else to do is unknown.

**Tested** in `desktop/tests/window/takes/passes.rs` with the rehearsal: three passes, about forty and 2,046, one captured, one refused, one on its way with a recording, the keyboard, focus when the take goes or its passes are folded, the wheel, and the smallest window. The lengths come from the number of frames that the room was given.

### Where a recording lost sound

What never arrived is silent in the recording. Whoever hears a hole there wants to know whether they sang it, and whoever chooses between two takes wants to know before they choose. So the take says it, each of its passes does, and the clip shows it.

**In the song file** the places belong to the sound, and not to the clip:

```json
"sounds": [{"id": "…", "file": "Vocal-….wav", "rate": 48000, "frames": 480000, "channels": 2,
            "lost": [{"from": 96000, "frames": 480}, {"from": 240000, "frames": 1200}]}]
```

Both numbers are frames of the file. The file never changes, and every clip that plays it says itself which part, how fast and in which direction. So a split, a crop, a reversed or slower copy and a crossfade show the right marks, and none of those edits knows that there are any. A second copy of the places on the clip would have to be right after every edit.

- **`lost` can be left out,** and is if nothing was. A program that doesn't know it plays the same song, so it needs [no announcement](../ARCHITECTURE.md#the-song-file).
- **The last one can be without `frames`.** The tape keeps 4,096 places. After that more can be missing, and nobody knows where. Then the words say `or more`, and no mark is drawn for it.
- **A place that can't be so is left out and said:** one that can't be read, is empty, not in the file, or not after the one before it. The others stay. It is no music, and nothing else means it.
- **Capture asks the tape again,** so the clip has the places even if the take couldn't say them. They are laid along the file just as its sound was, to the frame.

**In the record of the take** is only how long all of it is, in how many places, and where in the song the first begins. The tape has the rest. If that remark is damaged, only the remark is gone.

- **It takes up to two seconds after Stop.** A gap is noticed by the buffer after it, and the tape goes on for a moment. Then somebody else reads it, so nothing waits for that. Closing the song, or opening another, does wait.
- **On several tracks at once it counts once.** For whoever played, that was one moment.
- **A take of a loop speaks of the pass that `Capture` means,** and each pass of itself.
- **What isn't known isn't said.** If the program is gone within those two seconds, a take that is in the record of the song is asked again at the next start. One that has a file of its own by then says nothing, and that is every take of a loop. The clip of it still does.
- **The message can say more than the take.** It counts all of the recording, which goes on for up to two seconds after Stop. Nobody hears that part in the take.

**The marks** are drawn over the wave wherever a clip shows it: in the Arrangement, in an open clip, and in the previews of its sound and its crossfades. The small picture of a transient has none yet. Marks never cover each other, so however many places there are, there is at most one for every five points of a wave. The words don't count what is drawn. They count the time in the song, so a crossfade doesn't count it twice.

Measured once on 26 December 2026, in a test build with little optimization, on an Apple computer that was busy with other things. A clip 1,000 points wide with all 4,096 places in it, in a song that changes its tempo: 56 µs to find its 178 marks, and 77 µs for the words. The end of the same recording, where nothing is missing: 3 and 1 µs. Drawing 196 marks took 2.5 ms. All of that is done for every clip that has lost something, each time the Arrangement is built. How it is with many such clips in a release build is unknown.

**Tested.** `project/tests/gaps.rs` compares every frame of a file with three gaps with what the frame says itself, at five pairs of rates, four speeds, in windows and in both directions. `studio/tests/recording/lost.rs` sings into the rehearsal and loses 20 and 10 ms. Where that should be comes from the noise that was heard. The clip has the noise bit for bit everywhere else, silence there, and marks on exactly those frames, also after a kill. It also tests one pass of four, two tracks that lost the same moment, and a song that is closed right after Stop. `tape/tests/world/gaps.rs` compares a file that was made with what is said of it, where the clock of the song is 0.7 of a frame off and jumps soon after. `desktop/src/waves/tests/gaps.rs` has the places on screen, worked out by hand, `lost.rs` beside it the words for crossfades and for 40 cuts, and `desktop/tests/window/takes/lost.rs` what a screen reader is told. **Unknown:** how often a real input loses anything, and how a real one looks.

## Order of building

All of them are done.

1. Hold a list of takes in the studio and in the recovery record. An old record with one take opens as a list of one. Deleting a tape asks every take in the list.
2. Capture and discard by a take's id, with Undo.
3. Offer the passes of a loop.
4. Keep the places of lost frames, and mark the take and the clip.
5. Show the list in the window.

The first step alone ends the loss.

## What to test

- Three runs without Capture leave three takes, and each can be captured to the exact samples that were recorded.
- Capture, Undo, and then another edit, closing the song or a kill. The take is still there, to the sample.
- The same after the program is killed between runs, during a run and while the recovery record is written.
- Two takes that share a tape: discard one, capture the other.
- Each pass of a loop, to the sample, also after a restart.
- A failed take beside good ones. The [rules for that](recording.md#when-capture-cannot-write-the-take) don't change.
- A full disk with takes in the list. None of them goes.
- A record written before this change.

Expected samples come from the test's own input, never from the tape code.

### Recovery after a refusal

The last written performance may be the only good copy. Leave it and
its recordings together. If a later take cannot be made and the
unsaved song has changed, write that song and its sound locations to
another record. A restart offers both. The newer song claims no
performance. Continue to say that the take could not be kept.

Replace the extra copy on another edit. Remove it once a complete
record supersedes it, the song is saved, or Undo returns to the last
kept song. Check a failure while playing, Stop, two later edits, a
restart and Undo with [simulated recordings](../../crates/studio/tests/recording/refused.rs).

**When the next run starts (LIV-153).** The last finished take can
still be on the list because the player needs it or Undo can bring
it back. If its contents cannot fit even by themselves, a new live
performance must have its own record. Leave the earlier copy with its
files. The new one can replace a separate copy of later song edits
once it includes them. A temporary disk error still needs another try.
Report a take left out and a current take nearly full independently.
[Check both while playing](../../crates/studio/tests/recovery/long.rs).

**Naming a refusal (LIV-154).** If the complete performance still in
memory will not fit on disk, Capture can still use it while the song
is open. After restart, say that the full take could not be saved. A
file that was saved and then removed is a different problem. Only a
verified checkpoint of that same run can identify the earlier part.
Check a run with no earlier checkpoint and two consecutive restarts.
A refusal never turns the checkpoint into the finished take, even if
it is the only usable take on disk.

### Keeping a long performance with chance

LIV-72, 28 December 2026. Run
`cargo run --locked --release -p model --example chance_take`.
The [original failure](../reviews/2026-12-27i.md#the-performance-that-gets-too-long)
was at bar 241 on 16 tracks or 61 on 64. The [rule](../timing.md#note-chance)
now keeps 870 four-beat bars at 174 BPM with sixteen sixteenths per
bar and the first at 50%. Give each track its own source or launch
the same clip on every track. Never link the captured edits.

**Tested with full bars.** On 64 tracks the first warning is at bar
723. Bar 963 still fits and 964 fails. On 16 tracks the warning is
at 2,892 and the last full bar is 3,855. These are costs of this
particular phrase. A more varied rhythm or an edit can cost more.
[Model tests](../../crates/model/tests/long_takes.rs) count the hits
and their positions, and [recovery tests](../../crates/studio/tests/recovery/long.rs)
check Stop, Capture, Undo, dismissal and refusal.

**Measured on a Mac with M4 Max.** Launch independent clips at zero,
numbered 41 upwards, with note 17 uncertain. Use a Kick per track.
A release rehearsal made the same 870 bars in three ways. For the
first two, finalise 32 bars at a time with the original seed and
advance the turn number by the bars already written. Join the windows
and write one complete recovery record. The first uses the code at
`560462c`. The second uses the new writer and can reuse notes inside
each window. The last keeps the whole run together.

| Tracks | Method | Through verified write | File | Peak RSS |
| ---: | --- | ---: | ---: | ---: |
| 16 | Windows, explicit notes | 288 ms | 12.62 MB | 384 MB |
| 16 | Windows, copies | 105 ms | 2.47 MB | 153 MB |
| 16 | Whole run, copies | 101 ms | 2.47 MB | 150 MB |
| 64 | Windows, explicit notes | 1,131 ms | 50.51 MB | 1,476 MB |
| 64 | Windows, copies | 405 ms | 9.90 MB | 570 MB |
| 64 | Whole run, copies | 394 ms | 9.90 MB | 558 MB |

Medians of three fresh processes. Time sums scoring, making an editable
project and `Vault::keep`, including its read-back. It excludes the
keeper's wait and the subsequent reopening. Peak resident bytes from
`/usr/bin/time -l` include reopening alongside the original. A separate
player ran 256-frame blocks at 48 kHz throughout the timed work. All
36,457 blocks contained signal. No call to play exceeded 5.33 ms and
no event was reported late. This was a tight loop without hardware.
Scheduling on an interface is unknown.

The smaller record accounts for much of the gain. Finalising windows
would still require a new way to keep held keys, revisions and passes
across their edges. This comparison includes neither an incremental
journal nor a measurement of its sustained write load. Keep a single
pass for now and revisit if the cost of rebuilding it dominates.

**Tested separately.** Recover, capture, save, reopen and undo. Compare
the reopened export against the original draws on the Arrangement.
The mix and each stem agreed bit for bit over 57,643,865 frames
including the tail, with both shared and independent clips at both
track counts. A shorter [live comparison](../../crates/headless/tests/tempos/chance.rs)
checks the mix and both stems past the old limit on every run.

**Tested with extra fields, LIV-145.** Give each certain note one
`{"x":true}` field. The [field limit](../SECURITY.md) is shared even
when every track plays the same source. The [project test](../../crates/project/tests/chance.rs)
checks the warning and refusal. The [crossfade test](../../crates/project/tests/sources.rs)
puts fields on both sides of a cut. It warns by turn 250 and refuses
330. A refused take leaves the last complete checkpoint alone. After
a later tempo edit the two songs reopen separately.

**Measured on a Mac, 48 kHz and 174 BPM.** The same sixteen notes
per bar, with no edits. For each track count, launch a single source
on all tracks and then one per track. Both reached the same boundaries.
Sizes below are for the last full bar, one source per track, in bytes.

| Tracks | First warning | Last full bar | First refusal | Song text | Recovery record |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 16 | 274 | 364 | 365 | 13,837,995 | 6,086,452 |
| 64 | 69 | 91 | 92 | 13,954,018 | 6,190,925 |

In one optimised test run, making the take through verified write at
those last full bars took 324 and 333 ms respectively. This excludes
queueing, measuring the separate song text and running audio. The
fields ran out long before the file was full. Without them all four
870-bar runs wrote successfully. A separate recovery test varies the
file limit on identical music to check the warning from bytes alone.

**One sound in every bar (LIV-150).** Adding a single sound to
the same sixteen notes used to make Capture stop at 56 bars on 64
tracks. All four versions now reach 870 bars. The first note of
each bar has an even chance. A hit leaves all sixteen notes.
The [capacity tests](../../crates/model/tests/long_takes.rs) count
the hits and check where they fell, with and without the sound.

Measured once per case on a Mac in an optimised build. Launch at
174 BPM and 48 kHz with an imported 8,000-frame test file. Each track
either launches the same clip or has its own copy. Time runs from
making the take through writing and checking the recovery record.
It excludes playback, waiting in a queue, writing the separate song
text and reopening. Sizes are in bytes.

| Tracks | Source | Hits | Song text | Recovery record | Time |
| ---: | --- | ---: | ---: | ---: | ---: |
| 16 | Same | 6,800 | 31,244,642 | 3,598,995 | 251 ms |
| 16 | Separate | 6,940 | 31,292,907 | 3,627,135 | 237 ms |
| 64 | Same | 27,200 | 125,003,330 | 14,415,651 | 969 ms |
| 64 | Separate | 27,644 | 125,189,771 | 14,533,839 | 955 ms |

All four records reopened. Capture kept the sound and the counted
hits. Undo removed the placements. Four cuts per bar on 64 tracks
still shorten the set to 780 bars. The [timing rule](../timing.md)
gives the cost. The [loop test](../../crates/headless/tests/sounds/anchors.rs)
compares the live mix with the reopened mix and stem over five turns,
with a beat map and a reversed sound in a crossfade. No listening
test or physical input was involved.

### A 65th attack on the bar (LIV-151)

At 174 BPM, try one four-beat clip per track with a chance of 50%
on the first attack. A 65th note used to bring the first refusal
on 64 tracks forward from bar 253 to bar 16. Capture now checks
the whole set of hits at any width. It keeps an independent
placement for every turn.

**Bounded checks on Mac.** These are the first warning and the
first refusal, in bars. The rehearsal checked both sides of each
boundary. At most two notes per clip use chance. With more
distinct results the shared allowance can run out sooner.

| Notes | Warn on 16 tracks | Refuse on 16 | Warn on 64 | Refuse on 64 |
| ---: | ---: | ---: | ---: | ---: |
| 63 | 768 | 1025 | 192 | 257 |
| 64 | 757 | 1009 | 190 | 253 |
| 65 | 745 | 993 | 187 | 249 |
| 127 | 384 | 513 | 96 | 129 |
| 128 | 382 | 509 | 96 | 128 |
| 129 | 379 | 505 | 95 | 127 |

When every note has a 50% chance, few results repeat. On 64
tracks with 65 notes, warn at bar 12 and refuse bar 16. Each of
the first 15 turns costs 66 shared units per track, 63,360 in all.
The sixteenth would cost 67,584 in all. On 16 tracks warn at 47
and refuse 63. Both cases were checked on Mac and Linux. See
[the different draws](../../crates/model/tests/long_takes.rs).

**Measured on Mac at 48 kHz.** Use the [recovery fixture](../../crates/project/tests/recovery/dense.rs)
without extra fields. Number separate clips from 41 upwards. Launch
all at zero. For one draw, make the last note certain. For two, give
both 17 and 81 a 50% chance. At 66 notes add a certain attack on
key 62 at zero. Save the recovered take and open it again.

| Tracks | Bars | Notes | Draws | Song bytes | Recovery bytes |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 64 | 248 | 64 | 1 | 122,826,308 | 3,219,479 |
| 64 | 248 | 65 | 1 | 125,151,620 | 29,226,289 |
| 64 | 248 | 65 | 2 | 123,999,820 | 16,373,460 |
| 64 | 244 | 66 | 1 | 124,928,630 | 55,194,859 |
| 16 | 992 | 65 | 2 | 123,629,530 | 16,011,318 |

All five songs came back with identical text and no repairs.
The private writer abbreviates repeated lists of up to 64 plain
notes. With two draws, fewer turns keep all 65, so the record is
smaller. At 66 with just one uncertain note every turn has at
least 65 attacks. Even the shorter run then uses 55.2 MB per
checkpoint. Rewriting that much once per bar at 174 BPM would
need about 40 MB/s before recording any audio.

Both files still have a 1 GiB limit. Other takes, plugin
state and fields can fill the record sooner. This measures space.
It says nothing about how quickly a particular disk can keep up.
