# Can a Rune window host a live VST3 editor inline on macOS?

**Yes, in process, on one display.** Seven installed plugins from five UI toolkits ran inside a scrolling Rune rack at their own size. They took typing, scrolled, clipped, hid, resized, and survived 100 open and close cycles. The host has to follow the five rules below. Moving between displays of different density was not tried, because only one display was available.

Tested 24 December 2026 on macOS 27.0.1, Apple Silicon.

## Run it

```bash
./fetch.sh
```

```bash
./run-all.sh
```

`fetch.sh` downloads the pinned sources (about 290 MB). `run-all.sh` takes about three and a half minutes and needs the keyboard left alone. Logs and window captures land in `evidence/`, which git ignores. Real plugins are loaded, so they can write their own preferences. The script puts resized editors back to their first size. To try one plugin by hand:

```bash
cargo run -- run "/Library/Audio/Plug-Ins/VST3/Serum2.vst3"
```

## Results

Every result below ran unless it says otherwise. Nothing is claimed from compiling alone. "Test double" is a small `IPlugView` in `src/shim.mm` with known behavior. It is not a plugin. Keys and clicks were `NSEvent`s posted to the app's own event queue, not a physical keyboard or mouse.

| # | Exercise | Result | How | What happened |
|---|---|---|---|---|
| 1 | `NativeView` gives a usable parent and the editor attaches | Pass | Ran, 7 plugins | The slot's `NSView` arrives through `HasWindowHandle`, and `attached` accepts a child of it. |
| 2 | A fixed-size editor keeps its size | Pass | Ran, 7 plugins | With a slot 160×100 larger the editor centers. With one 120×80 smaller it clips. It never stretches. A view added straight to Rune's container was stretched from 10×10 to 400×300, so the wrapper is required. |
| 3 | Plugin asks for a resize, including inside `attached` | Pass | Ran | Massive X changed size inside `attached`. Ozone 10 resized from a corner drag, in 7 requests. Cutline and Pro-Q 4 accepted host resizes. The test double did both plugin cases. |
| 4 | 100 attach and detach cycles | Pass, with one memory problem | Ran, 7 plugins | No crash and no leaked view, both reusing one slot and with a new slot each time. Vital's memory grew. See below. |
| 5a | Scroll, clip, hide, show | Pass | Ran, 7 plugins | Clipping never resized the editor, and clipped parts took no clicks. Hidden editors stayed attached. |
| 5b | Move between displays of different density | **Not tried** | Read in source | One display, at 2×. Rune handles the scale change for its own surface. What a plugin does is unknown. |
| 6 | Typing works, `Space` comes back, nothing acts twice | Pass, with the right hook | Ran, 7 plugins; typing in 2 | `12 3` went into Vital and Serum 2 once per key and the host saw nothing. Cutline also kept those keys, but no text showed, so that one is unclear. `Space` and `⌘K` reached the host exactly once in all seven. Massive X and Ozone 10 held keyboard focus and handed both back. The others leave focus with the host after a click on their background. When the test double uses `Space`, the host doesn't see it. |
| 7 | Host popover over the editor | Works, with limits | Ran, 7 plugins | Rune cuts the popover's shape out of the editor, so it shows on top and takes clicks. Its shadow stops at the editor's edge. A translucent popover shows Rune's background, not the plugin. A modal hides the whole editor. |

## What the host must do

1. **Put a wrapper between Rune's slot and the plugin.** Rune resizes its direct children. On `resizeView`, size the wrapper's child and call `onSize` inside that call, then update Rune's layout. Rune catches up on its next frame.
2. **Wait for `in_window()` before attaching.** Rune draws nothing while its window is fully covered, so a slot created then isn't mounted until the window shows again. Scrolling and hiding wait too. With the window covered part-way through, attaching without waiting put 19 of 60 editors on screen. Waiting put up all 60. Slots that were already mounted were fine.
3. **Take `Space` in `App::on_key_capture`, not `App::on_key`.** After a click in the editor, Rune treats its slot as the focused control and reads `Space` as pressing it. The key is dropped. Other unused keys do arrive. With `on_key` alone, `Space` never reached the host while Massive X, Ozone 10 or the test double had focus. Add `--no-capture` to an `auto` run to see it.
4. **Don't also forward keys to `IPlugView::onKeyDown`.** Unused keys already come back through the responder chain. All seven plugins declined `Space` and `a` through `onKeyDown`, so forwarding gained nothing here.
5. **Tear plugins down in `App::on_quit`.** `App::run` never returns on macOS. Quitting with an editor open was clean in Vital, Serum 2 and Ozone 10 this way. It also exited cleanly without the hook, but in a plain test process, exiting with a plugin still loaded crashed all 42 plugins that loaded.

## Vital's memory

Each open and close of Vital's editor kept about 33 MB, or 600 MB to 3.9 GB over 100 cycles. The memory is `IOSurface`s, two per open, and idling did not release it. **Rune is not the cause.** A plain `NSWindow` driven by `[NSApp run]` grew at the same rate. The same window driven by short nested run loops did not. The reason is unknown. No other plugin grew like this. A host that keeps an editor alive while hidden, instead of closing it, would mostly avoid it.

## What this means for choosing Rune

- **Inline editors are not a reason to reject Rune on macOS.** Keep it as the candidate.
- **It doesn't settle Windows or Linux.** Rune uses different code there, and none of it ran.
- **It doesn't settle plugins in a separate process.** `docs/SECURITY.md` assumes that for releases. These editors shared the host's process. Whether an editor can sit inline when its plugin runs elsewhere is unknown on every platform, and it matters more to the architecture than anything found here. Test that next.
- **Rune is pre-release.** The `Space` behavior and slot mounting are details to recheck on each update.

**Proposed change to `docs/DESIGN.md` section 13.** It says we can't draw on top of an editor. On macOS with Rune we can, for opaque surfaces. The rule to open menus clear of editors is still sensible until Windows and Linux are tested, but the reason given should change.

## Not covered

- Display density changes, physical keyboard and mouse, input methods, and accessibility.
- Menus and extra windows that a plugin opens itself.
- Wheel scrolling over an editor. The rack moved for the test double and for none of the seven plugins. They may use or drop the wheel; this wasn't separated.
- Audio, saved plugin state, and more than one editor open at a time.
- soothe2 didn't load within 40 seconds, cause unknown. Uhbik has no Apple Silicon build. A scanner needs a time limit and a clear message for both.

## Exact versions

| Source | Revision |
|---|---|
| `anomalyco/rune` | `75744cec4665b9e11516d1a69f31c588cdef3e9a`, crates at its lockfile's versions |
| `vst3_pluginterfaces` (SDK 3.8.1) | `4f547e8e102b47de4a8b8aaf343c73b700786372` |
| `vst3_base` | `fcf9da0bd27a16f7f03773a3a39822f28f5c8477`, fetched but not used |
| `vst3_public_sdk` | `586dc5e6c8012c3e4b01c79389375cbe96bdb1da` |
| Rust | 1.100.1. Rune pins 1.99.1, which was not used. |

| Plugin | Version | Editor's view |
|---|---|---|
| Vital | 1.5.1 | JUCE, OpenGL |
| Serum | 1.3.6.8 | VSTGUI |
| Serum 2 | 2.0.22 | VSTGUI |
| Massive X | 1.5.0 | Native Instruments, Qt |
| Ozone 10 | 10.4.0 | iZotope, OpenGL |
| FabFilter Pro-Q 4 | 4.02 | FabFilter. An expired trial, so its purchase dialog covered the controls. |
| Cutline | 4.1.0 | JUCE with Visage |
