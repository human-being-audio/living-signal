# Find sounds

**Built 27 December 2026.** In the Project menu choose **Find sounds**
or press ⌘F. Choose a folder. Each word in Search can be part of a file
or folder name. Return moves to the first match. Arrows move through
the list. Return on a file starts and stops an audition. The songs
behind it can play on. Escape stops the audition and closes the list.

On the waveform choose a start with a click, the arrows or an
accessibility action. Each step is one percent of the file, a tenth of
that with Shift. Audition plays up to ten seconds once. A new choice
stays quiet until asked to play. The two marks are where to start and
where the sound is now.

**Add to new track** puts the whole file at Start, even in a song with
no tracks. In the Arrangement the new clip is selected and brought into
view unless someone has moved on while the file was read. Undo removes
the clip and its track together. A file that changed since the audition
has to be heard again before it can be added from this list.

**On keys** opens the [sampler](sampler.md#choosing-the-interval)
on the selected file. Choose the exact interval there. **Apply** adds
an instrument on a new track. From a sampler's **Find sound**, only
the choice for that instrument is offered. Cancel returns to the same
search, with the same file selected.

## What plays

The existing [reader](../../crates/studio/src/library.rs) checks the
file and converts it to the output rate. It has a separate 8 MiB page
pool for auditions. One verified file can stay open, under the same
size and modification time checks as a song. Moving within it can reuse
the view. Add checks the bytes again. A song keeps neither the chosen
folder nor any authority to read from it.

The import queue must finish every file. A search or an audition can
replace a waiting request. They have separate workers. A cancelled read
of a long file can stop between reads. A stalled system call can still
hold up the next request. No result can start playing on its own after
cancellation, including after A, B and A again.

[Only the speakers](../timing.md#auditioning-a-sound) hear the excerpt.
One buffer can be playing and another can be waiting to play. Spent
buffers go back through a bounded channel. If it is full the audio
thread keeps the last one until it fits. A buffer holds at most
1,920,000 pairs of floats. No search, file read or release of that
memory takes place on the audio thread.

## Evidence

**Tested on a simulated output.** The [comparison with and without an
audition](../../crates/studio/tests/metronome.rs) queues a scene,
auditions and cancels. The output differs. The meters, scope, Capture,
saved song apart from fresh ids, mix and stems agree.
[Counted](../../crates/studio/tests/heap.rs) no heap activity in the
callback through start, replacement, cancellation or completion.
[Folder tests](../../crates/studio/tests/finding.rs) include a changed
file, a link put in place of a folder, a cold seek in a long recording
and a collected song moved away from its source. The
[window tests](../../crates/desktop/tests/window/sounds/finding.rs)
use the folder picker, keyboard, pointer and accessibility actions.

**Measured on one Mac, release build.** In a local folder of 8,001
entries, 8,000 empty WAV names and one generated stereo file at
48 kHz, two walks took 17 and 27 ms. A hundred two-word searches took
30 and 42 ms. The 20-minute file took 1.74 s to verify and prepare.
Starting again at 50, 90, 17, 70 and 0 percent took 4.5 to 4.6 ms
each, including a 1 ms poll. Repeating verification every time had
taken 1.78 s each. Checked for non-silent samples after every seek.
These are observations on a local disk. No physical output, screen
reader, external or network disk was tried.
