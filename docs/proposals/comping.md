# Take lanes

## A phrase from each pass

After Stop, Capture the take as usual. The last complete pass with a
change plays. If there was none, use the part in progress. Keep the
other audio passes under it. Capture of one numbered pass still writes
only that pass and leaves the take available. A run captured while it
is still playing can have more passes to come.

A pass and a take have different jobs. The take remembers a performance
of the song, with notes, mixer moves and launches. A take lane offers
a recording for part of one source clip. A swipe changes audio only.
[Timing and examples](../timing.md#picking-phrases-from-a-recording).

- Start a swipe on a lane, drag across the phrase in either direction
  and release. Keep the earlier choices on both sides. One Undo undoes
  the whole swipe, even on several microphones.
- Show what each pass recorded. A lane that stops early has no more
  choices after that, even if the tape itself runs on. Draw places
  where sound was lost on the lane they belong to.
- Listen to the chosen part before committing it. Keep the current
  choices in the song during an audition. Listen to the dry sound of
  the linked microphones for up to ten seconds, at the song's tempo. Move the join, slip the
  reading and set the length of the fade as one would for other cuts.
- Link microphones only by request. Show which ones move together.
  Check all the choices and the common input clock first. Do not
  assume two simultaneous tracks belong to the same instrument.

## In the song

A song using this needs `take-lanes`. Each entry in `comps` has an id,
a length in quarters, one list of picks and the lanes of its member
clips. Keep each clip's lanes together under its persistent id. Picks
name passes, never their positions in a view. Pass 1 on screen has
number 0 in the file. A pick owns its start and ends at the following
start or the end of the comp.

```json
{
  "id": "ec00000000000001",
  "length": "4",
  "picks": [{"at":"0","pass":0},{"at":"2","pass":1}],
  "members": [{
    "clip": "cc00000000000001",
    "lanes": [
      {"pass":0,"sound":"a100000000000001","at":"0","end":"4","from":96000,"to":192000},
      {"pass":1,"sound":"a100000000000001","at":"0","end":"4","from":192000,"to":288000}
    ]
  }]
}
```

`at` and `end` are beats of the clip. `from` and `to` are the
corresponding interval of original file frames, with the first
included and the last excluded. A pass can use a different file
from its neighbour. Multiple passes from one input can share a WAV.

The member clip keeps its ordinary numbered cuts. These say exactly
how to read each pick, including later edits and the outgoing side
of a fade. Playback and export never traverse a list of takes. A
change to the picks and the corresponding cuts is one transaction.
Only the chosen readings need audio at playback. Save As collects
even the unused sources.

Opening the editor can bring in a pass that no cut uses. Ask the
ordinary sound readers for just the files around the selected row,
up to seven at a time. Distinguish a file that is being checked
from one that is missing. Use the library's checks, cache and disk
limits. A picture on its own must never rebuild the playing song.
Release these extra readings on leaving their rows or closing the
editor. A pass that enters the comp belongs to playback then.

Preserve an unreadable group in the song and say which one it was.
Leave the last ordinary cuts playable. A damaged group has no
authority to change a surviving clip. Never replace an unavailable
pass with the next one.

## Playing a comp

When microphones have been linked, [beat anchors](beat-map.md) work
on the corresponding cuts in one edit. All the microphones use one
search for Keep pitch. This requires the same file lengths even if
the chosen phrases fit on the shorter tape. A new pick
starts with the original recording heard in *Hear pass*. The pieces
on either side keep their own clocks. *Make independent* keeps the
microphones of the chosen phrase together.

Tested in rehearsal on macOS in `studio/tests/recording/jam.rs`.
Launch a drum clip while recording two inputs. Pick a phrase, add
two 65-frame crossfades, save, reopen and export. Compare the stems
and mix with the original input samples, including a 37-frame delay
on the second microphone. In another run record a half-level copy,
move a hit 1,800 frames, choose Keep pitch and check that every
sample stays at half level through the joins. Check the live and
reference engines against the sum. In the window save twelve
separate takes to a new folder, remove the originals, reopen the
copy and pick the last pass for the first time. Testing a real
performance with microphones and listening is still open.

## Cost while mixing

A fader edit used to copy the song and check every pass on every
track. Keep that transaction for edits that can change a clip, a
file, a map or the group. Run
`cargo run --release -p project --example faders` to measure the
song edit alone. Keep the same cuts in the comparison without lanes.
These are microseconds per change on a busy M4 Max, the median of
six runs at each revision in alternating order. Each run takes the
median of 41 groups of ten changes, alternating with and without
lanes. This does not measure the delay until the change is heard.

| Groups | Phrases per group | Before | After | After without lanes |
| ---: | ---: | ---: | ---: | ---: |
| 32 | 8 | 17.1 | 4.0 | 3.7 |
| 128 | 16 | 96.4 | 14.8 | 9.6 |
| 512 | 32 | 634.1 | 61.3 | 36.9 |
