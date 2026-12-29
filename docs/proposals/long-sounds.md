# Long sounds from disk

**Status: built,** 26 December 2026. It is the first part of [a break at 174](../GOALS.md#order-of-work). The [contract for sounds](contracts.md#4-sounds) has decided what a song says of a sound and what the audio side gets. Nothing in the song file changes.

## Why

Until now every sound that a song plays was in memory as a whole. Measured on 26 December 2026 with a release build, on an M4 Max that was busy with other things, for one stereo file of 20 minutes:

| | At the song's rate | From 44.1 to 48 kHz |
|---|---:|---:|
| Until it can be played | 1.5 s | 7.9 s |
| Memory at most | 925 MB | 1.3 GB |
| Memory for as long as the song is open | 460 MB | 460 MB |

So ten takes of that length needed 4.6 GB, and a sound couldn't last more than 20 minutes at all.

## What changes

- **A short sound stays in memory as a whole.** That is one of up to 2^20 frames, 21.8 seconds at 48 kHz. A loop of 15 bars at 174 BPM fits. It never waits for anything, and nothing about it changes.
- **A longer one stays on the disk.** Memory has its overview and those **pages** of it that are heard now, soon or lately. A page has 8,192 frames, 170 ms at 48 kHz.
- **All long sounds share room for 256 MB of pages.** The page that nobody has asked for the longest makes way.
- **A file can be as large as a WAV file can say,** which is 4 GB. That is three hours of stereo at 48 kHz and 32 bits.
- **At most 128 long files are open at once.** macOS gives a program 256 open files unless it asks for more, and songs, tapes and plugins need some too. The next long file is missing, and the song says why. Sounds that no clip plays any more are closed first.

## Ways to do it

| | For | Against |
|---|---|---|
| **Pages that everybody shares** | An old and a new engine, several tracks and the drawing use the same ones. Backwards, a jump and a crossfade are only other pages | Whoever reads has to notice if a page is replaced meanwhile |
| A queue for each voice, filled from the disk | The usual way, and simple while a sound runs straight on | A new engine, a jump, a turn and a crossfade each need a queue of their own, and that queue starts empty |
| Let the system map the file into memory | Hardly any code | The audio thread would wait for the disk, which [must never happen](../PRODUCT.md#5-nothing-interrupts-the-audio). A file that gets shorter would end the program. It needs `unsafe` |

We take the first.

## How it goes

1. **A cue is known 50 ms before it is heard.** The thread that hands it over marks the pages that it needs.
2. **Whoever plays marks what comes next,** about a second and a half ahead in its direction. A mark is one bit. It never waits.
3. **A thread of its own brings what is marked,** the most urgent first. If the file has another rate, it converts that page. The converter works out each frame from its place alone, so a page is the same to the bit as that part of the whole.
4. **A page is copied by number.** The number changes before the page is written over and again after that. If it isn't the same before and after a copy, the copy doesn't count. So a wrong frame is never played.

Keep the [actual start](../timing.md#the-first-frame-of-a-launch) in memory.
A six-beat offset at 120 BPM and 48 kHz used to leave 9,600 silent frames
when the disk did no work until 200 ms after launch. Retain the beginnings
of the selections too, after the places where the clips will really start.
The cache gives the starts up to half of its room. A playing voice can
still displace them when there is no other room. The reader brings them
back as soon as it can.

**Built and tested on 27 December 2026.** The
[launch list](../../crates/headless/src/reel/starts.rs) changes with
the song and as each track hands over its next bar. A slot and its scene
can have two different deadlines. Keep both starts and the next launch
already promised. Use the Arrangement to look up a placement's start
once per edit. On the current bar only the frame comparisons repeat.
Prepare the nearest two pages for each launch before spending spare room
on changes of reading within its first 200 ms and then continuations,
followed by the starts of placements and selections. Pages only count once. An anchored sound can get eight times
faster at the next anchor, so use the maximum step. The corresponding
filter tells us how many neighbours it needs.

In the [stopped-disk tests](../../crates/headless/tests/sounds/starts.rs),
each 200 ms at 48 kHz matched the samples in the file with the expected
gain. Tests include a tempo edit, reversed and mapped sounds, half speed
from 96 kHz, a crossfade, an attack one frame before a page boundary
and a [second cut in a distant part of the file](../reviews/2026-12-27.md).
With one page of room there is none to reserve. The same launch still
lands on the bar and the player counts the gap. A
[reopened song](../../crates/studio/tests/sounds/long.rs) uses an actual
24-second file. A look at its samples without a read request checks what
was there before the launch.

### Who can wait

| Who asks | If a page isn't there |
|---|---|
| The engine that is heard | It doesn't wait. The frames are silent, and the song names the sound once until it is started again |
| A new engine that catches up, before anybody hears it | It waits for each page, 25 ms at most. If the disk doesn't answer by then, nobody waits again until it does |
| A song that is about to start | The same |
| An export | It waits for as long as it takes. If the file can't be read any more, the export ends and says which one it was |
| The drawing | It shows the overview, and draws again once the page is there. It asks last and only for what is near the screen. No page that is in use goes for it, and no beginning |

### What is checked

Before a file can play, check its hash and prepare its overview. The hash covers the whole file. The file stays open. Each page is only taken if the file still has the size and the time of change that it had. A file that has changed since is missing, and the song says so.

The overview and the [likely attacks](transients.md) of a long sound are worked out at the rate of its file. So it needn't be converted once only for that. With a short sound they are worked out at the song's rate, as before.

The forward search for attacks also finds the waveform peaks and checks
the headroom for changing speed. The backward search starts with the last
two pages still in memory. A failed read stops either search. In the
[five-page test](../../crates/sound/src/long/scan/tests.rs) the searches
read five pages forward and three on the way back. The last page has
only 77 frames. The peaks used to need another five reads.

If a long file is played at another rate, its overview and what is heard don't share the same steps. Far out, the last column of a cut can then show up to 6 ms of what comes after it in the file. Close up it can't. At another [speed](sound-clips.md) a hit can be drawn one column early or late, for the same reason.

## What it costs

Measured on 26 December 2026 with a release build, on the same busy M4 Max and its own disk, with the same two files of 20 minutes:

| | At the song's rate | From 44.1 to 48 kHz |
|---|---:|---:|
| Until it can be played | 1.8 to 1.9 s | 1.6 to 1.8 s |
| Memory of the whole program, 16 tracks playing | 287 MB | 286 MB |
| Frames that were not there in time | 0 | 0 |
| A jump to another place, all 16 tracks | 4 to 7 ms | 28 to 45 ms |
| Processor time for a block of 256 frames, at most | 2.2 ms | 0.7 ms |

Each of the 16 tracks played another place in the file for 24 seconds, as fast as it would be heard, with a jump every two seconds (`cargo run --release -p studio --example long -- FILE`). These times include the hash and the overview. They predate the change that combines the waveform and forward attack search.

A block of 256 frames has to be ready within 5.3 ms. In these runs up to 13 of 7,400 weren't, and one took 137 ms. That points to the computer: they ran on a thread without priority, next to other programs. In three of the runs somebody looked at such blocks while they were late. Their thread could have run and got no processor. It never waited for a lock or a disk. A thread beside it that shares nothing with the program was held up as often, once for 173 ms. Nobody looked at the one of 137 ms.

**Tested** with small files, and with real ones of 24 seconds: each part of a long sound is the same to the bit as of the whole, at all rates, speeds and in both directions. The same song from disk and from memory sounds the same in both engines, in an export and in a stem, even if there is room for three pages only. A file that changes while it is played is silent from then on, and named. An export stops there. A picture drawn from the disk ends up the same as one from memory.

**Unknown:** how it does with a real sound card, whose thread has priority, disks other than the one in this computer, Windows and Linux, and whether an hour of recording can be captured and played.

## Not in this step

- Playing a file before all of it has been checked.
- Fading out before a gap. If the disk is too slow, the sound breaks off.
- Files of more than 4 GB, and files other than WAV.
