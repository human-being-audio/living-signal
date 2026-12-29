# 0004. Pass work to and from an audio callback

**Implemented on 26 December 2026.** Use
[rtrb 0.4.1](https://docs.rs/rtrb/0.4.1/rtrb/) where a single producer
and a single consumer meet the audio callback. This covers edited engines,
new stages, their returns, and input blocks for the recorder. One thread
owns each end. Other communication stays as it was.

## Why

The standard bounded channel has a gap between claiming a slot and
publishing its contents. A try operation on the other end can retry in
that gap. A worker can lose the processor at any instruction. The audio
callback must be able to carry on.

Here only one producer can write the next slot. It publishes the tail
after the write. A consumer that sees the old tail can simply report
empty. It publishes the head after reading. A producer that sees the
old head can report full. Inspection of the pinned source shows no
loop waiting for the other end in push, pop or the abandoned check.
A caller gets its work back if a send fails. A closed writer can still
have messages to be read.

Keep one slot for a new stage or edit and two for returns. A return
that has no room stays on the audio side. Playback can carry on. The
recorder has room for ten seconds plus its lead-in and two long blocks.
A full recorder leaves the earlier sound alone. Monitoring and meters
still get the new sound. Set the rings up and tear them down off the
audio thread. The last end dropped frees any contents.

## Alternatives

All six candidates passed a two-slot queue exercise. Read empty, write
two boxed blocks, recover a third block on full, then read both in
order. Each block held 4,096 numbers of 64 bits. Eleven trials of
100,000 batches on one thread, release mode on an Apple M2 Pro, Rust
1.100.1. Times are the medians in nanoseconds per batch, measured
with other work running. They tell us about overhead in that exercise
only. They give no upper bound on callback time.

| Candidate | ns | What rules it in or out |
| --- | ---: | --- |
| Standard sync_channel | 34.6 | A peer can be paused with a slot claimed. |
| crossbeam-queue 0.3.14 | 29.1 | Retries with backoff. |
| concurrent-queue 2.5.0 | 29.2 | Even the one-slot queue has a busy wait. |
| Two preallocated boxes per pair of slots, crossbeam-utils 0.8.23 | 50.5 | Our prototype needs an exchange at each end of a transfer. |
| heapless 0.9.4 | 11.0 | The split ends borrow the queue. Our ends move independently. |
| rtrb 0.4.1 | 12.2 | Owned ends. No retries on push or pop. No other runtime dependencies. |

The release of 25 October 2026 is available under MIT or Apache 2.0.
We use it without default features. All checks of the two ends, their
capacities and what to do on failure belong to Living Signal.

## Evidence

The [handover tests](../../crates/headless/src/handover/tests.rs)
hold an unpublished write and an unread slot, count destruction on
close and run through many wraps across threads. The
[heap tests](../../crates/studio/tests/heap.rs) count allocations and
deallocations through edits and input pressure. The
[recorder tests](../../crates/tape/src/ear.rs) check enough room for
each buffer size and preserve earlier samples under a stall.
This evidence is by inspection and testing. It does not establish a
hardware dropout rate or a bound on the work of a device or helper.

## One device in two engines

During an edit both engines can refer to the same processor. Only the
one being heard runs it. It writes some of its output into a history
so the next engine can catch up. The editor can replace a request
before the player has seen it. This needs one current value, with one
owner at a time. The rings above still carry the ordered transfers.

Use `AtomicCell` from crossbeam-utils 0.8.23 without default features.
The release of 5 September 2026 is available under MIT or Apache 2.0.
It brings no other runtime dependency. A boxed trait object takes two
words. We put it in one more box at setup so each exchange moves just
one pointer. A compile-time assertion checks that the cell is lock-free
on every target we build.

Each [slot](../../crates/engine/src/kept/slot.rs) starts full. Taking
the box leaves the slot empty. Only the owner can return the box. The
callback makes one attempt and never retries in that block. If the
editor has the next history, the player keeps the current one. A second
claim on the processor itself would leave a gap. The two engines must
never both run it for the same frame.

The editor can yield while the player swaps a pair of pointers. It
checks for an unread request while it has the slot. Checking earlier
could mistake a new history for an old one. Superseded requests and
retired histories are freed off the callback.

**Tested.** We held each slot open, raced 4,096 requests against 8,192
reads and checked that the reader could skip ahead but could never go
back. The allocation test leaves the player holding the last reference
to its first history. It counts the release in the editor and no heap
activity in the callback. These tests do not cover every interleaving.
