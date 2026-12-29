# Sound in clips

**Status: built on 25 December 2026,** as far as this step goes. What is for ever was decided here first.

## What it is

A clip can hold sounds beside its notes. It is launched, placed, looped, captured, split and undone like any other clip. A track plays it in front of its devices, together with its instrument if it has one.

A clip holds **pieces** of sounds: each has a file, the frame it begins on, and its place in the clip. Most clips have one piece from their first beat on. There can be several because capturing has to write down what was heard. If someone plays along with a loop for two bars, the new clip has their notes and both turns of the loop. Putting several takes together will need the same.

## What a file says

```json
"sounds": [{
  "id": "…", "name": "Vocal", "file": "Vocal-4e6b3deb.wav",
  "hash": "sha256 of the file", "rate": 44100, "frames": 352800, "channels": 2
}],
"clips": [{
  "id": "…", "name": "Vocal", "length": "16", "notes": [],
  "sounds": [{ "at": "0", "length": "8", "offset": "1/2", "reading": { "sound": "…", "from": "0" } }]
}]
```

- **A sound is known by what is in it.** The hash is that of the whole file. `file` is only where to look first. A file with that name and something else in it is another sound, and isn't played.
- **`file` has the start of the hash in it,** so two sounds with one name hardly ever meet in the folder, and nothing has to be renamed when a song is saved. If something else has got the name all the same, the sound gets one with twice as much of its hash, up to all of it, and the song says so. A sound is also looked for under those names.
- **`from` counts frames of the file,** not seconds and not beats, because that is the only exact way to say where in it something is. It is one part of [how the sound is read](contracts.md#a-reading-as-built).
- **`at`, `length` and `offset` are beats,** and mean what they do for a clip on the Arrangement. A piece is heard until the next one begins, or for `length` if it has one. `offset` is what is missing from its beginning. The last two are left out if there is nothing to say.
- [Speed](varispeed.md) belongs to the reading. A change of speed changes the pitch with it.

## Where the files are

In a folder called `Sounds` beside the song. Several songs in one folder share it. A file in it is never changed and never deleted by us. Saving copies in what isn't there yet, and only then writes the song, so at every moment the song that is there has its sounds. A song without any stays one file.

A file that is there already is only trusted if we know what is in it.
Reading an hour of stereo at 48 kHz took 0.4 to 0.8 s, depending on its
bits (measured on 25 December 2026, Mac mini, Apple M2 Pro, its own disk).
A slow disk takes far longer. So `Checked` in `crates/project` remembers
the hash for as long as the path, file identity, size and modification
time stay the same. A file moved over another can match its size and
time. Use the identity of the open file to tell them apart. A change
in place that preserves both size and time can still go unnoticed.
Reading and copying happen on a thread of their own. Saving waits a quarter
of a second for it, which is nearly always enough, and lets everybody go
on after that. The song is then written as it was when it was saved, and
counts as unsaved until it is there.

A song can come from anyone, and so can the files beside it. So one is read as far as it said it was long, and no further. If it goes on, it has changed. One that is larger than 4 GB is not read at all, because a WAV file can't say that it is. A [long one](long-sounds.md) is read once to check it and then stays open. Whatever is read from it later only counts if its size and its time of change are still the same. Whoever leaves the program while the song is still being saved waits for three seconds at most. If that isn't enough, the song is kept like all work that is not saved.

A file with something else in it is left alone. If the sound is nowhere else, the song is saved without it and says which one that is.

Until a song is saved for the first time, its sounds stay where they came from. That place is never written into a song, because it says something about the computer it is on. Only the unsaved work that is kept in case the program stops has it.

A song can come from anyone. Its sounds are only looked for in that folder, by a plain name, and one with anything else in it is not played.

## Time

A sound runs at its own speed. Tempo doesn't stretch it. It begins when its clip begins, and again each time that the clip repeats, and is cut off there if it is longer. The rest is silence if it is shorter.

A device is told *when a sound began*, not when to play and when to stop. From that and the frame it is on, it knows which frame of the sound it needs. So a clip that is cut in two goes on across the cut without anybody being told, a new engine comes in on the right frame, and both engines have to agree to the bit.

- A clip that starts part way in, because it was split or captured, begins as far into the sound as those beats last there. At another tempo that is another place in the sound.
- A sound that stops or starts part way fades over 64 frames, so that it doesn't click. One that starts at its beginning has its attack as it is.
- The song's sample rate is reached once, when the file is read, by a filter with a stop band 120 dB down. It is worked out in the same arithmetic everywhere. A file that has the song's rate already is played bit for bit.

## Editing

A [sound window](sound-edits.md) can restrict the source to an exact interval, play it backwards and fade either end. A song without those edits takes the original path.

## Not in this step

Use [Gain](gain.md) to balance cuts and [Crossfade](crossfades.md) to join them. Still to come are stretching to the tempo, moving a piece within its clip in the window, and files other than WAV. A [long sound](long-sounds.md) is played from the disk, which changes nothing of the above.
