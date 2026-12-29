# Can a VST3 editor sit inline in Rune while the plugin runs in another process?

**Yes, on macOS.** Seven installed plugins ran in their own process and showed inside a scrolling Rune rack, live and at their own size. They took clicks, typing and menus, and their controls moved as fast as in one process. When a plugin crashed or hung, the host kept running at full speed.

It costs two things. The plugin process makes two private Core Animation calls. And the host has to carry all input across, which took most of the work and is where new plugins will find new problems. What wasn't tried is listed under "Not covered".

Tested 24 December 2026 on macOS 27.0.1 (26A434), Apple M2 Pro, one 60 Hz display at 1×, with three editors repeated at 2×.

## Run it

```bash
./fetch.sh
```

```bash
./run-all.sh
```

`fetch.sh` downloads the pinned sources, about 290 MB. `run-all.sh` takes about five minutes and needs the keyboard left alone. So does `./smooth.sh`, which measures dragging. `./hardened.sh` repeats the input checks under the hardened runtime. Real plugins are loaded, so they can write their own preferences. Logs and captures land in `evidence/`, which git ignores. To try one by hand, with buttons to kill and hang the plugin:

```bash
cargo run --offline -- run "/Library/Audio/Plug-Ins/VST3/Serum2.vst3"
```

## How it works

The plugin process puts the editor in an ordinary borderless window, all but transparent and exactly over the slot. The host shows that window's Core Animation context in a layer inside Rune's slot. The window server composites it, so no pixels are copied and neither process waits for the other. Input arrives in the host, crosses a socket, and is replayed. Anything the plugin doesn't use comes back.

## Ways it could work

| Approach | Private API | Finding |
|---|---|---|
| **Share the plugin window's own layer context** | Two calls in the plugin process: `-[CALayer context]` and `contextId`. The host side is public. | **Built. Works.** Ran with plain drawing, Metal and OpenGL. |
| Public `CARemoteLayerClient` alone | None | **Ran, failed.** AppKit takes a view's layer back out of it. Even a plain colored layer showed nothing, cause unknown. Apple calls these classes [legacy](https://developer.apple.com/documentation/quartzcore/caremotelayerclient). |
| BrowserEngineKit layer sharing | None | **Read in SDK.** Marked unavailable on macOS in the 27.3 SDK. |
| `IOSurface` pictures, captured by the plugin process from its own window | None | **Read in SDK, not tried.** ScreenCaptureKit says a process can capture its own windows without asking the user. Needs the same input work, and adds a capture step. The best fallback if the private calls ever go. |
| A borderless window that follows the slot | None | **Read in SDK, not tried.** `addChildWindow` takes a window object, so it can't join windows from two processes. The host would have to chase position, stacking and clipping. |
| Remote view service | All of it, for our own service (`NSRemoteView`) | **Read in SDK, not tried.** The public version, ExtensionKit, hosts app extensions. Those reportedly must be sandboxed, which `docs/SECURITY.md` rules out for plugins. I couldn't open Apple's own answer to confirm that. Audio Units have a public out-of-process option. VST3 has none. |

**Notarization.** Apple's engineers say [notarization is not App Review](https://developer.apple.com/forums/thread/702740), and that private API is unsupported and can change without warning. So the risk is a macOS update breaking it, not a rejected build. Chromium [declares the same family of private classes](https://chromium.googlesource.com/chromium/src/+/HEAD/ui/base/cocoa/remote_layer_api.h). An ad hoc build with the hardened runtime worked with no exceptions, and the process that loads plugins needed only library validation turned off. Real notarization was not tried.

## Results

Everything here ran unless it says otherwise. "Double" is a small test editor with known behavior, not a plugin. Clicks and keys were `NSEvent`s posted to the host, not a physical mouse or keyboard, except where a result says "by hand".

| # | Check | Result | What happened |
|---|---|---|---|
| 1 | Inline at its own size, scrolls, clips | **Pass**, 7 plugins and the double | A larger slot centers the editor and a smaller one clips it. It never stretches. It scrolls with the rack, and clipped parts take no clicks. A host popover covers it. |
| 2 | Redraws smoothly while dragging | **Pass**, 5 plugins and the double. Massive X and Pro-Q 4 not shown. | See below. |
| 3 | Clicks, drags, wheel, typing, pop-up menus | **Pass**, with gaps | `12 3` typed into Vital, Serum 2 and Cutline stayed in the plugin. It showed no text in Cutline, as in one process. Native menus opened beside their buttons in both Serums, and Vital and Massive X drew their own. Choosing an item by clicking ran on the double. Press, slide and release chose an item in Serum 2, done by hand by the user. An unused wheel scrolled the rack for the double and for no plugin, as in one process. |
| 3 | `Space` returns, and no key acts twice | **Pass**, 7 plugins and the double | An unused `Space` came back once, 14 to 17 ms after it was pressed. About half of that is the wait in the host's own event queue. |
| 4 | Plugin resizes itself, also while attaching | **Pass** | Massive X and the double changed size inside `attached`. Ozone 10 resized from its corner. Cutline and Pro-Q 4 accepted host resizes. 30 quick open and close cycles were clean in all seven. |
| 5 | Kill the plugin process | **Pass**, 7 plugins and the double | The slot empties, the host misses no frame, `Space` works, and the editor opens again in a new process. |
| 6 | Plugin process hangs | **Pass**, 7 plugins and the double | The last picture stays up. The rack scrolls and the longest host frame was 17 ms. The first `Space` waits 150 to 158 ms, later ones under 1 ms. Neither acts again when the plugin recovers. |
| 7 | Plugin opens its own window or dialog | **Pass**, Vital, Ozone 10 and the double | Vital's file dialog, Ozone's preset window, and an alert, window and file dialog from the double each took the keyboard and gave it back. The host kept drawing behind them. With the machine very busy, the handover once took over 1.4 s. |

### Dragging, read off the display

A recorder process read frames from the screen while one control was dragged for four seconds. Runs took turns between one process and two.

| | One process | Two processes |
|---|---|---|
| New pictures a second, on a 60 Hz display: double, Vital, Serum, Serum 2, Ozone 10 | 59 to 61 | 56 to 61 |
| Double's drawing lands in the same frame as the host's | 279 of 289 frames | 565 of 586 frames |
| Longest gap between host frames | up to 70 ms, and 531 ms once in an earlier Ozone 10 run | up to 21 ms |

From the host's view to the plugin having handled an event took a median of 0.04 to 4.3 ms, depending on the plugin. Cutline reacted to only part of the drag, equally in both modes. Massive X didn't react to a posted drag in either mode, so its steady redraw is unproven. Pro-Q 4's expired trial covers its controls.

## What the host must do

Each of these came from something that broke.

1. **Keep the plugin's window just above the host's, and not quite transparent.** At alpha 0, or behind the host, the plugin's drawing doesn't refresh the screen. Serum 2 stood still through a whole drag, and window captures hid it, because taking one forces a redraw. Alpha 1/255 fixed it, which can shift a color by one step at most. The window isn't clipped to the rack, so it can lie over other parts of the screen, but clicks pass through it.
2. **Keep the plugin process from becoming the active app.** Otherwise it takes the keyboard when it launches. Massive X and Ozone 10 still got to the front until their own requests were ignored. Lend it focus only while it shows a window with a title bar, then take it back.
3. **Answer "which window is under the pointer?" for the plugin.** JUCE ignores a click if the window server names another window, and the server always names the host's. Until this was fixed, Vital showed perfectly and ignored every click. JUCE's source has the check, and Serum 1 and Cutline contain the same call.
4. **Give each key one owner.** Both processes share one word of memory per key press, and whoever claims it first acts. If the plugin hasn't answered in 150 ms, the host takes the key. This is what stops `Space` acting twice after a hang.
5. **Hand mouse events straight to the editor, and merge drags that pile up.** Going through AppKit's queue a second time cost a whole frame. Without merging, Ozone 10 fell behind its own redraws and stopped responding.
6. **Wait for each open and close to be answered.** Sent back to back, they closed Massive X as it opened, and it crashed inside its own code. After the fix it survived every run, over 120 cycles.
7. **Receive messages in a way that nests.** A plugin can open a menu or dialog from inside any call. Messages on the main queue would stop until it closed.

## What this means

**For isolating plugins by default.** The two goals can hold at once on macOS, so inline editors are no reason to run plugins in the host. Isolation also helps the interface: a plugin that is slow to draw no longer slows the host. What remains is the audio cost, which this didn't measure, and the private calls. Keep a separate plugin window as the fallback. The plugin process already owns one, so a musician would see the editor in a floating window, and nothing else would change. `docs/PRODUCT.md` lists isolation as open. This supports its current assumption and doesn't settle it. Proposed for `docs/SECURITY.md` section 3: on macOS an isolated plugin's editor can stay inline, with a separate window as the fallback.

**For choosing Rune.** Rune needed no changes and got in the way of nothing. Its slot is a plain `NSView`, which is all the technique needs, so another framework with the same would do as well. This is not a reason to pick Rune, but the reason to doubt it is gone on macOS. Windows and Linux are untested, and they decide the rest.

## Not covered

- **By hand, only one gesture in one plugin was confirmed:** press, slide and release on a Serum 2 menu. Posted events couldn't do that even in an ordinary app. Everything else about a physical mouse and keyboard is untested.
- **Not tried:** dragging files into a plugin or MIDI out of it, input methods and dead keys, trackpad momentum, knobs that hide the pointer, moving between displays of different density, full screen, several editors at once, and x86 plugins.
- **VoiceOver probably can't see into the editor.** The host's slot has no accessible contents. Not tested.
- **A dialog can end up behind the host** if you click the host while it's open.
- Audio, what isolation adds to it, plugin state, Windows and Linux.

## Exact versions

| Source | Revision |
|---|---|
| `anomalyco/rune` | `75744cec4665b9e11516d1a69f31c588cdef3e9a` |
| `vst3_pluginterfaces` (SDK 3.8.1) | `4f547e8e102b47de4a8b8aaf343c73b700786372` |
| `vst3_public_sdk` | `586dc5e6c8012c3e4b01c79389375cbe96bdb1da` |
| `vst3_base`, fetched but not used | `fcf9da0bd27a16f7f03773a3a39822f28f5c8477` |
| Rust, Xcode, macOS SDK | 1.100.1, 27.3 (27C47), 27.3 |

Plugins: Vital 1.5.1, Serum 1.3.6.8, Serum 2 2.0.22, Massive X 1.5.0, Ozone 10 10.4.0, FabFilter Pro-Q 4 4.02 (expired trial), Cutline 4.1.0. All ran as Apple Silicon.
