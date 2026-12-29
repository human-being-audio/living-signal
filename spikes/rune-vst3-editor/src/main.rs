//! Throwaway spike: can a Rune window host a live VST3 editor inline on macOS?
//! `probe <vst3> [--cycles n]`  survey one plugin in a plain NSWindow, no Rune
//! `run <vst3>`          open it in a Rune window and leave it to you
//! `auto fake`           the same against an IPlugView test double with known behaviour
//! `auto <vst3> [opts]`  run the scripted exercises, print results, quit
//!    --text x,y[,n]     click n times at x,y (editor points) to focus a text field
//!    --text2 x,y[,n]    a further click first, for fields behind a tab or button
//!    --corner           drag the editor's bottom-right corner to make the plugin ask for a resize
//!    --cycles n         attach/detach cycles (default 100)
//!    --no-wait          attach to a new slot without waiting for it to be in the window
//!    --no-events        cycles send no NSEvent, so AppKit never drains its outer pool
//!    --linger s         after the cycles, idle this long and measure memory again
//!    --part p           only shape, input, cycles or slots, so parts can run side by side
//!    --place x,y        window offset from the screen's top left, for side by side runs
//!    --window w,h       window size in points (default 1180,860)
//!    --no-capture       take Space in App::on_key instead of on_key_capture, as Rune apps usually do
//!    --quit-attached    quit with the editor still open
//!    --no-quit-hook     quit without tearing the plugin down first
mod ffi;

use ffi::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rune::*;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_void};

const BAR: f32 = 44.0;
const PAD: f32 = 24.0;
const LEAD: f32 = 40.0;
/// Editor origin in window points while the rack is unscrolled.
const EX: f64 = PAD as f64;
const EY: f64 = (BAR + PAD + LEAD + PAD) as f64;

struct S {
    slot: NativeView,
    /// Last size negotiated with the plugin.
    editor: (f32, f32),
    /// Overrides the slot size, to make it larger or smaller than the editor.
    slot_size: Option<(f32, f32)>,
    mounted: bool,
    popover: bool,
    modal: bool,
    glass: bool,
    space: u32,
    keys: Vec<String>,
    item_clicks: u32,
    script: VecDeque<Step>,
    next_at: f64,
    name: String,
    fails: u32,
    await_slot: bool,
    pause_covered: bool,
    stalled: bool,
}
type Act = Box<dyn FnOnce(&mut S, &mut Tx)>;
struct Step(f64, Act);

thread_local!(static APP: RefCell<Option<AppHandle<S>>> = const { RefCell::new(None) });

extern "C" fn log(s: *const c_char) {
    println!("  shim  {}", unsafe { CStr::from_ptr(s) }.to_string_lossy());
}
/// Called on the main thread, possibly deep inside the plugin's own call. Only queues work.
extern "C" fn resized(w: i32, h: i32) {
    APP.with(|a| {
        if let Some(a) = &*a.borrow() {
            a.update(move |s: &mut S, _| s.editor = (w as f32, h as f32));
        }
    });
}

fn button(key: &'static str, label: &'static str, f: impl Fn(&mut S, &mut Tx) + 'static) -> El {
    row().key(key).role("button").label(label).hit().h(26.0).px(10.0).items_center().radius(5.0)
        .fill(oklch(0.36, 0.0, 0.0))
        .on_press(f)
        .child(text(label).font(TextStyle::new(12.0, 500.0)).color(Color::WHITE))
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let (w, h) = s.slot_size.unwrap_or(s.editor);
    let mut slot = el().key("slot").size(w, h).fill(oklch(0.30, 0.05, 250.0));
    if s.mounted {
        slot = slot.native_view(&s.slot);
    }
    let bar = row().key("bar").w_full().h(BAR).px(12.0).gap(10.0).items_center()
        .fill(oklch(0.25, 0.0, 0.0))
        .child(button("menu", "Menu", |s, _| s.popover = !s.popover))
        .child(button("mount", "Mount", |s, _| s.mounted = !s.mounted))
        .child(button("dialog", "Dialog", |s, _| s.modal = true))
        .child(text(format!("host Space {}   other keys {}", s.space, s.keys.len()))
            .font(TextStyle::new(12.0, 500.0)).color(Color::WHITE));
    let rack = col().w_full().padding(PAD).gap(PAD)
        .child(el().key("lead").w_full().h(LEAD).fill(oklch(0.27, 0.0, 0.0)))
        .child(slot)
        .child(el().key("tail").w_full().h(1600.0).fill(oklch(0.27, 0.0, 0.0)));
    let mut root = col().w_full().h_full().fill(oklch(0.20, 0.0, 0.0))
        .child(bar)
        .child(col().key("rack").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(rack));
    if s.popover {
        root = root.child(
            col().key("pop").anchored("menu", Side::Bottom, Align::Start, 8.0)
                .size(240.0, 260.0).radius(12.0).padding(12.0).gap(12.0)
                .fill(if s.glass { oklcha(0.92, 0.0, 0.0, 0.5) } else { oklch(0.92, 0.0, 0.0) })
                .shadow(12.0, 36.0, Color::BLACK.alpha(0.9))
                .child(text("Host popover").font(TextStyle::new(14.0, 600.0)).color(Color::BLACK))
                .child(el().h(130.0).w_full().fill(oklch(0.80, 0.10, 140.0)))
                .child(button("item", "Item", |s, _| s.item_clicks += 1)),
        );
    }
    if s.modal {
        root = root.child(
            el().key("modal").absolute(300.0, 200.0).size(300.0, 160.0).radius(12.0)
                .fill(oklch(0.92, 0.0, 0.0))
                .modal(true, |s: &mut S| s.modal = false),
        );
    }
    root
}

fn on_key(s: &mut S, e: &KeyEvent, _: &mut Tx) -> bool {
    if e.key == Key::Text(" ".into()) {
        s.space += 1;
    } else {
        s.keys.push(format!("{:?}", e.key));
    }
    true
}

/// Rune's run loop never returns on macOS, so code after `app.run()` can't tear plugins down. This
/// hook can. (In `probe`, returning from main without unloading crashed every plugin tried.)
fn on_quit(_: &mut S, _: &mut Tx) {
    unsafe {
        let was_open = sp_attached();
        let ok = !was_open || sp_detach();
        sp_unload();
        println!("QUIT  editor open={was_open} detached cleanly={ok}, plugin unloaded");
    }
}

/// Runs before Rune's own routing. Without it Rune treats Space as a press of the focused slot
/// and drops it.
fn on_capture(s: &mut S, e: &KeyEvent, tx: &mut Tx) -> bool {
    let take = e.key == Key::Text(" ".into()) && !tx.text_focused();
    s.space += take as u32;
    take
}

fn poll(s: &mut S, now: f64, tx: &mut Tx) -> bool {
    if s.script.is_empty() {
        return false;
    }
    if now < s.next_at {
        tx.wake_at(s.next_at);
        return false;
    }
    // Rune applies scrolling and hiding only when it draws, so don't judge them while covered.
    if s.pause_covered && unsafe { sp_covered() } {
        s.next_at = now + 0.6;
        tx.wake_at(now + 0.1);
        return false;
    }
    // Rune mounts a new slot on its next drawn frame, and draws none while the window is covered.
    if s.await_slot && !s.slot.in_window() {
        if now - s.next_at > 1.0 && !s.stalled {
            s.stalled = true;
            println!("INFO  4 slot still not in the window after 1 s: window covered={}", unsafe { sp_covered() });
        }
        tx.wake_at(now + 0.02);
        return false;
    }
    (s.await_slot, s.stalled) = (false, false);
    let Step(_, act) = s.script.pop_front().unwrap();
    act(s, tx);
    if let Some(Step(wait, _)) = s.script.front() {
        s.next_at = now + wait;
        tx.wake_at(s.next_at);
    }
    true
}

//--- Small helpers for the script ------------------------------------------
impl S {
    fn check(&mut self, ok: bool, what: &str, seen: impl std::fmt::Display) {
        // A keyboard result means nothing if another app had the keyboard.
        let void = what.starts_with('6') && unsafe { sp_is_key() } == 0;
        println!("{}  {what}: {seen}", if void { "VOID" } else if ok { "PASS" } else { "FAIL" });
        self.fails += (void || !ok) as u32;
    }
    fn container(&self) -> *mut c_void {
        match self.slot.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::AppKit(h)) => h.ns_view.as_ptr(),
            _ => std::ptr::null_mut(),
        }
    }
    fn shot(&self, what: &str) {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/evidence");
        let _ = std::fs::create_dir_all(dir);
        let id = unsafe { sp_window_number() };
        // Only this window, never the rest of the screen.
        let _ = std::process::Command::new("/usr/sbin/screencapture")
            .args(["-x", "-o", &format!("-l{id}"), &format!("{dir}/{}-{what}.png", self.name)])
            .spawn();
    }
}
fn info(what: &str, seen: impl std::fmt::Display) {
    println!("INFO  {what}: {seen}");
}
fn geo() -> SpGeometry {
    let mut g = SpGeometry::default();
    unsafe { sp_geometry(&mut g) };
    g
}
fn live() -> (i32, i32) {
    let (mut a, mut b) = (0, 0);
    unsafe { sp_live(&mut a, &mut b) };
    (a, b)
}
fn counts() -> [i32; 5] {
    let mut n = [0; 5];
    unsafe { sp_resize_counts(n.as_mut_ptr()) };
    n
}
fn view_size() -> (f64, f64, bool) {
    let (mut w, mut h, mut can) = (0, 0, false);
    unsafe { sp_view_size(&mut w, &mut h, &mut can) };
    (w as f64, h as f64, can)
}
fn read(f: unsafe extern "C" fn(*mut c_char, i32) -> i32) -> (i32, String) {
    let mut b = [0 as c_char; 512];
    let r = unsafe { f(b.as_mut_ptr(), 512) };
    (r, unsafe { CStr::from_ptr(b.as_ptr()) }.to_string_lossy().into_owned())
}
fn click(x: f64, y: f64, n: i32) {
    for i in 1..=n {
        unsafe {
            sp_mouse(1, x, y, i);
            sp_mouse(2, x, y, i);
        }
    }
}
fn key(c: &str, code: u16) {
    let c = CString::new(c).unwrap();
    unsafe { sp_key(c.as_ptr(), code, 0) }
}
fn hit(x: f64, y: f64) -> &'static str {
    ["nothing", "plugin", "host"][unsafe { sp_hit(x, y) } as usize]
}

struct Opts {
    text: Option<(f64, f64, i32)>,
    text2: Option<(f64, f64, i32)>,
    corner: bool,
    cycles: u32,
    quit_attached: bool,
    fake: bool,
    linger: f64,
    nudge: bool,
    wait: bool,
    part: String,
    place: (i32, i32),
}

fn attach(s: &mut S) {
    unsafe { sp_defer(1, s.container()) }
}
fn detach() {
    unsafe { sp_defer(0, std::ptr::null_mut()) }
}

fn script(o: Opts) -> VecDeque<Step> {
    let mut q: Vec<Step> = Vec::new();
    let part = |p: &str| o.part == "all" || o.part == p;
    let (dx, dy) = o.place;
    macro_rules! at { ($wait:expr, $f:expr) => { q.push(Step($wait, Box::new($f))) } }

    // 1. Parent NSView and attach.
    let front = Some(o.part == "all" || o.part == "input");
    at!(0.8, move |s: &mut S, _: &mut Tx| {
        if let Some(front) = front {
            unsafe { if front { sp_activate() } else { sp_place(dx, dy) } };
        }
        info("displays", read(sp_displays).1);
        let c = s.container();
        s.check(!c.is_null() && s.slot.in_window(), "1 slot has a parent NSView in a window", format!("{:?}", s.slot));
        let mut r = [0.0; 4];
        unsafe { sp_stretch_control(c, r.as_mut_ptr()) };
        info("2 control: a 10x10 view put straight in Rune's container becomes", format!("{}x{}", r[2], r[3]));
        attach(s);
    });
    at!(1.5, |s, _| {
        let (w, h, can) = view_size();
        let g = geo();
        s.check(unsafe { sp_attached() } && g.plug_views > 0 && g.in_window == 1, "1 editor attached through IPlugView",
            format!("{w}x{h} canResize={can} plugin views={} backing={}x", g.plug_views, g.backing));
        s.check(g.parent[2] == w && g.parent[3] == h && g.plug[2] == w && g.plug[3] == h, "2 parent and plugin view at the editor's own size",
            format!("parent {}x{} plugin view {}x{}", g.parent[2], g.parent[3], g.plug[2], g.plug[3]));
        let n = counts();
        info("3 resizeView calls", format!("{}, inside attached() {}, of those to a new size {}", n[0], n[1], n[4]));
        unsafe { sp_dump(9) };
        s.shot("1-attached");
        FIRST.set((w as i32, h as i32));
    });
    if part("shape") {
    at!(0.4, |s, _| {
        let (w, h, _) = view_size();
        s.slot_size = Some((w as f32 + 160.0, h as f32 + 100.0));
    });
    // 2. Slot larger, then smaller, than the editor.
    at!(0.6, |s, _| {
        let (w, h, _) = view_size();
        let g = geo();
        s.check(g.container[2] == w + 160.0 && g.parent == [80.0, 50.0, w, h] && g.plug[2] == w && g.plug[3] == h, "2 larger slot centres the editor unstretched",
            format!("container {}x{} parent {:?}", g.container[2], g.container[3], g.parent));
        s.shot("2-larger-slot");
        s.slot_size = Some((w as f32 - 120.0, h as f32 - 80.0));
    });
    at!(0.6, |s, _| {
        let (w, h, _) = view_size();
        let g = geo();
        s.check(g.container[2] == w - 120.0 && g.parent == [0.0, 0.0, w, h] && g.plug[2] == w && g.plug[3] == h, "2 smaller slot clips the editor unstretched",
            format!("container {}x{} parent {:?}", g.container[2], g.container[3], g.parent));
        s.check(hit(EX + w - 60.0, EY + 40.0) != "plugin", "2 clipped part takes no clicks", hit(EX + w - 60.0, EY + 40.0));
        s.shot("2-smaller-slot");
        s.slot_size = None;
    });
    // 3. Resizes after attach.
    let (gw, gh) = if o.corner { (-190, -120) } else { (90, 60) }; // smaller keeps the corner on screen
    at!(0.6, move |s: &mut S, _: &mut Tx| {
        let (w, h, can) = view_size();
        if !can {
            return info("3 host resize", "editor says canResize=false, so not tried");
        }
        let (mut ow, mut oh) = (0, 0);
        let ok = unsafe { sp_host_resize(w as i32 + gw, h as i32 + gh, &mut ow, &mut oh) };
        let now = view_size();
        s.check(ok && now.0 == ow as f64 && now.1 == oh as f64, "3 host resize through checkSizeConstraint and onSize",
            format!("{w}x{h} asked {gw:+},{gh:+} constrained to {ow}x{oh} now {}x{}", now.0, now.1));
    });
    at!(0.6, |s, _| {
        let (w, h, _) = view_size();
        let g = geo();
        s.check(g.container[2] == w && g.container[3] == h && g.plug[2] == w && g.plug[3] == h, "3 Rune layout followed the size", format!("container {}x{} editor {w}x{h}", g.container[2], g.container[3]));
    });
    if o.corner {
        at!(0.3, |_, _| {
            let (w, h, _) = view_size();
            OLD.set((w, h));
            CORNER.set((EX + w - 5.0, EY + h - 5.0, counts()[0]));
            unsafe { sp_mouse(1, EX + w - 5.0, EY + h - 5.0, 1) };
        });
        for i in 1..=8 {
            at!(0.05, move |_: &mut S, _: &mut Tx| {
                let (x, y, _) = CORNER.get();
                let d = i as f64 * 12.0;
                unsafe { sp_mouse(if i == 8 { 2 } else { 6 }, x + d, y + d * 0.7, 1) };
            });
        }
        at!(0.6, |s, _| {
            let before = CORNER.with(|c| c.get().2);
            let (w, h, _) = view_size();
            let g = geo();
            let (ow, oh) = OLD.get();
            s.check(counts()[0] > before && w > ow && g.container[2] == w && g.parent[2] == w && g.plug[2] == w, "3 plugin-initiated resize by dragging its corner",
                format!("{} resizeView calls, editor {ow}x{oh} -> {w}x{h}, container {}x{}, plugin view {}x{}", counts()[0] - before, g.container[2], g.container[3], g.plug[2], g.plug[3]));
            s.shot("3-plugin-resized");
        });
    }
    if o.fake {
        at!(0.2, |_, _| unsafe { sp_fake_ask(560, 380) });
        at!(0.5, |s, _| {
            let (w, h, _) = view_size();
            let g = geo();
            s.check(w == 560.0 && g.container[2] == w && g.container[3] == h && g.parent[2] == w && g.plug[2] == w, "3 plugin asks for a new size after attach",
                format!("editor {w}x{h}, container {}x{}, plugin view {}x{}", g.container[2], g.container[3], g.plug[2], g.plug[3]));
        });
    }
    // 5. Scroll, clip, hide, show.
    at!(0.4, |s, tx| {
        info("5 before scroll", hit(EX + 60.0, EY + 20.0));
        tx.scroll_to_instant("rack", 0.0, 200.0);
        s.slot_size = None;
    });
    at!(0.5, |s, _| {
        let (w, h, _) = view_size();
        let g = geo();
        let cut = 200.0 - (EY - BAR as f64);
        s.check(g.parent[2] == w && g.parent[3] == h && g.clip[1] == BAR as f64 && g.container[1] == -cut, "5 scrolled slot is clipped at the rack edge, not resized",
            format!("clip {:?} container {:?} visible {:?}", g.clip, g.container, g.visible));
        s.check(hit(EX + 60.0, BAR as f64 - 10.0) != "plugin", "5 no plugin above the rack edge", hit(EX + 60.0, BAR as f64 - 10.0));
        s.check(hit(EX + 60.0, BAR as f64 + 20.0) == "plugin", "5 plugin takes clicks below the edge", hit(EX + 60.0, BAR as f64 + 20.0));
        s.shot("5-scrolled");
        unsafe { sp_wheel(EX + 60.0, BAR as f64 + 60.0, 60) };
    });
    at!(0.6, |_, tx| {
        info("5 wheel over the editor moved the rack by", 200.0 - (EY - BAR as f64) + geo().container[1]);
        tx.scroll_to_instant("rack", 0.0, 1400.0);
    });
    at!(0.5, |s, tx| {
        let g = geo();
        s.check(g.hidden == 1 && unsafe { sp_attached() }, "5 scrolled fully away: hidden and still attached", format!("hidden={}", g.hidden));
        tx.scroll_to_instant("rack", 0.0, 0.0);
    });
    at!(0.4, |s, _| {
        info("5 back in view, hidden", geo().hidden);
        s.mounted = false;
    });
    at!(0.4, |s, _| {
        let g = geo();
        s.check(g.hidden == 1 && g.in_window == 1 && hit(EX + 60.0, EY + 60.0) != "plugin", "5 unmounted slot: hidden, still in window, takes no clicks",
            format!("hidden={} in_window={} hit={}", g.hidden, g.in_window, hit(EX + 60.0, EY + 60.0)));
        s.shot("5-hidden");
        s.mounted = true;
    });
    at!(0.6, |s, _| {
        let (w, h, _) = view_size();
        let g = geo();
        s.check(g.hidden == 0 && g.plug[2] == w && g.plug[3] == h && hit(EX + 60.0, EY + 60.0) == "plugin", "5 shown again at the same size", format!("{}x{}", g.plug[2], g.plug[3]));
        s.shot("5-shown");
    });
    // Some plugins save their window size as a preference, so leave it as we found it.
    at!(0.3, |s, _| {
        let ((fw, fh), (w, h, can)) = (FIRST.get(), view_size());
        if can && (w as i32, h as i32) != (fw, fh) {
            let (mut ow, mut oh) = (0, 0);
            unsafe { sp_host_resize(fw, fh, &mut ow, &mut oh) };
            s.check((ow, oh) == (fw, fh), "3 editor put back to its first size", format!("{ow}x{oh}"));
        }
    });
    }
    if part("input") {
    // 6. Keyboard. Every check needs our window to be key, so say so when it isn't.
    at!(0.3, |s, _| {
        unsafe { sp_activate() };
        s.space = 0;
        s.keys.clear();
        click(EX - 12.0, EY + 10.0, 1);
    });
    at!(0.4, |_, _| {
        info("6 focus after clicking host background", read(sp_focus).1);
        key(" ", 49);
    });
    at!(0.4, |s, _| {
        let n = s.space;
        s.check(n == 1, "6 Space reaches the host with host focus", format!("{n} (key window={})", unsafe { sp_is_key() }));
        s.space = 0;
        s.keys.clear();
        let (_, h, _) = view_size();
        click(EX + 3.0, EY + h - 3.0, 1); // editor background
    });
    at!(0.4, |_, _| {
        let f = read(sp_focus);
        info("6 focus after clicking the editor background", format!("{} inside plugin={}", f.1, f.0));
        key(" ", 49);
    });
    at!(0.4, |s, _| {
        let n = s.space;
        s.check(n == 1, "6 Space after clicking the editor reaches the host once", format!("{n}, focus {:?}", read(sp_focus)));
        s.space = 0;
        s.keys.clear();
        let r = unsafe { sp_plug_key_down(32, 7, 0) };
        info("6 IPlugView::onKeyDown(Space) returned", if r == 0 { "handled" } else { "not handled" });
        info("6 IPlugView::onKeyDown(a) returned", if unsafe { sp_plug_key_down(97, 0, 0) } == 0 { "handled" } else { "not handled" });
        unsafe { sp_key(c"k".as_ptr(), 40, 1 << 20) };
    });
    at!(0.4, |s, _| {
        let n = s.keys.iter().filter(|k| k.contains("Command")).count();
        s.check(n == 1, "6 Cmd+K with the editor focused reaches the host once", format!("{:?}", s.keys));
    });
    if let Some((x, y, n)) = o.text {
        if let Some((x2, y2, n2)) = o.text2 {
            at!(0.3, move |_: &mut S, _: &mut Tx| click(EX + x2, EY + y2, n2));
        }
        at!(0.8, move |_: &mut S, _: &mut Tx| click(EX + x, EY + y, n));
        at!(0.8, |s: &mut S, _: &mut Tx| {
            let f = read(sp_focus);
            let t = read(sp_focus_text);
            info("6 text field focus", format!("{} inside plugin={} text={:?}", f.1, f.0, t.1));
            s.shot("6-text-focused");
            s.space = 0;
            s.keys.clear();
            for (c, k) in [("1", 18), ("2", 19), (" ", 49), ("3", 20)] {
                key(c, k);
            }
        });
        at!(0.8, |s: &mut S, _: &mut Tx| {
            let t = read(sp_focus_text);
            let (sp, others) = (s.space, s.keys.len());
            info("6 text after typing `12 3`", format!("{:?}", t.1));
            s.check(sp == 0 && others == 0, "6 keys typed in the field do not also reach the host", format!("host Space {sp}, other keys {others}"));
            s.shot("6-text-typed");
            key("\r", 36);
        });
        at!(0.5, |s: &mut S, _: &mut Tx| {
            info("6 after Return", format!("focus {:?}, host saw {:?}", read(sp_focus), s.keys));
            click(EX - 12.0, EY + 10.0, 1); // Return may leave the field focused, so click away
        });
        at!(0.4, |s: &mut S, _: &mut Tx| {
            s.space = 0;
            s.keys.clear();
            key(" ", 49);
        });
        at!(0.4, |s: &mut S, _: &mut Tx| {
            let n = s.space;
            s.check(n == 1, "6 Space after leaving the field reaches the host once", format!("{n}, focus {:?}", read(sp_focus)));
            s.shot("6-text-left");
        });
    }
    if o.fake {
        // Pads sit at (20..140, h-120..h-60) and (160..280, same) from the top left.
        at!(0.3, |_, _| click(EX + 80.0, EY + view_size().1 - 90.0, 1));
        at!(0.3, |s, _| {
            s.space = 0;
            s.keys.clear();
            BASE.with(|b| b.set(((0, 0), 0.0, unsafe { sp_pad_keys() })));
            PASSED.with(|p| p.set(unsafe { sp_passed_up() }));
            key("z", 6);
            key(" ", 49);
            key("x", 7);
        });
        at!(0.4, |s, _| {
            let used = unsafe { sp_pad_keys() } - BASE.with(|b| b.get().2);
            let up = unsafe { sp_passed_up() } - PASSED.with(|p| p.get());
            let sp = s.space;
            info("6 declined keys passed up the responder chain", format!("{up}, host other keys {:?}", s.keys));
            s.check(used == 1 && sp == 1 && s.keys.len() == 1, "6 pad that uses z: plugin acts on z only, host gets Space and x once each", format!("pad {used}, host Space {sp}, other {:?}", s.keys));
            click(EX + 220.0, EY + view_size().1 - 90.0, 1);
        });
        at!(0.3, |s, _| {
            s.space = 0;
            s.keys.clear();
            BASE.with(|b| b.set(((0, 0), 0.0, unsafe { sp_pad_keys() })));
            key(" ", 49);
        });
        at!(0.4, |s, _| {
            let used = unsafe { sp_pad_keys() } - BASE.with(|b| b.get().2);
            let sp = s.space;
            s.check(used == 1 && sp == 0, "6 pad that uses Space: host does not also act", format!("pad {used}, host Space {sp}"));
        });
    }
    // 7. Host popover and modal over the editor.
    at!(0.3, |s, _| s.popover = true);
    at!(0.7, |s, _| {
        s.check(hit(60.0, EY + 40.0) != "plugin", "7 popover area over the editor belongs to the host", hit(60.0, EY + 40.0));
        s.check(hit(EX + 300.0, EY + 40.0) == "plugin", "7 editor beside the popover still takes clicks", hit(EX + 300.0, EY + 40.0));
        s.shot("7-popover");
        s.item_clicks = 0;
        click(40.0, 39.0 + 12.0 + 18.0 + 12.0 + 130.0 + 12.0 + 13.0, 1);
    });
    at!(0.5, |s, _| {
        let n = s.item_clicks;
        s.check(n == 1, "7 popover item over the editor is clickable", n);
        s.glass = true;
    });
    at!(0.5, |s, _| {
        s.shot("7-popover-translucent");
    });
    at!(0.3, |s, _| {
        s.glass = false;
        s.popover = false;
    });
    at!(0.5, |s, _| {
        s.check(hit(60.0, EY + 40.0) == "plugin", "7 editor gets the area back when the popover closes", hit(60.0, EY + 40.0));
        s.shot("7-popover-closed");
        s.modal = true;
    });
    at!(0.6, |s, _| {
        s.check(geo().hidden == 1, "7 modal hides the editor", format!("hidden={}", geo().hidden));
        s.shot("7-modal");
        s.modal = false;
    });
    at!(0.5, |s, _| {
        s.check(geo().hidden == 0 && unsafe { sp_attached() }, "7 editor returns after the modal", format!("hidden={}", geo().hidden));
    });
    }
    if part("cycles") || part("slots") {
    at!(0.2, |_, _| detach());
    // 4. Attach and detach, first in one slot, then with a new slot each time.
    let cycles = o.cycles;
    let nudge = o.nudge;
    let wait = o.wait;
    for (fresh, label) in [(false, "same slot"), (true, "new slot each time")] {
        if !part(if fresh { "slots" } else { "cycles" }) {
            continue;
        }
        for i in 0..cycles + 5 {
            at!(if fresh { 0.05 } else { 0.03 }, move |s: &mut S, _: &mut Tx| {
                if fresh {
                    s.slot = NativeView::new();
                    s.await_slot = wait;
                }
                if i % 25 == 5 {
                    info("4 footprint", format!("{:.0} MB after {} cycles", unsafe { sp_footprint_mb() }, i - 5));
                }
                if i == 5 {
                    BASE.with(|b| b.set((live(), unsafe { sp_footprint_mb() }, 0)));
                }
            });
            at!(if fresh { 0.05 } else { 0.0 }, move |s: &mut S, _: &mut Tx| attach(s));
            at!(0.06, move |_: &mut S, _: &mut Tx| {
                let g = geo();
                // Count only cycles where the editor was really on screen when it was closed.
                if unsafe { sp_attached() } && g.in_window == 1 && g.hidden == 0 && g.plug_views > 0 {
                    BASE.with(|b| { let v = b.get(); b.set((v.0, v.1, v.2 + 1)) });
                }
                detach();
                if nudge {
                    unsafe { sp_nudge() };
                }
            });
        }
        at!(1.5, move |s: &mut S, _: &mut Tx| {
            let (base, mb, n) = BASE.with(|b| b.get());
            let now = live();
            s.check(n as u32 == cycles && now.0 == 0 && now.1 == 0, &format!("4 {cycles} attach/detach cycles, {label}"),
                format!("{n} attached and on screen, live host views {} -> {}, live plugin views {} -> {}, footprint {mb:.0} -> {:.0} MB", base.0, now.0, base.1, now.1, unsafe { sp_footprint_mb() }));
        });
    }
    if o.linger > 0.0 {
        at!(o.linger, |_, _| info("4 footprint", format!("{:.0} MB after idling", unsafe { sp_footprint_mb() })));
    }
    // Still usable afterwards.
    at!(0.3, |s, _| attach(s));
    at!(1.0, |s, _| {
        let (w, h, _) = view_size();
        let g = geo();
        s.check(g.plug[2] == w && g.plug[3] == h && g.hidden == 0, "4 editor still attaches after the cycles", format!("{}x{} in_window={} hidden={} window covered={}", g.plug[2], g.plug[3], g.in_window, g.hidden, unsafe { sp_covered() }));
        s.shot("8-after-cycles");
    });
    }
    let keep = o.quit_attached;
    at!(1.0, move |_: &mut S, _: &mut Tx| if !keep { detach() });
    at!(0.5, |s, tx| {
        println!("DONE  {} failed", s.fails);
        tx.quit();
    });
    q.into()
}
thread_local! {
    static PASSED: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
    static FIRST: std::cell::Cell<(i32, i32)> = const { std::cell::Cell::new((0, 0)) };
    static OLD: std::cell::Cell<(f64, f64)> = const { std::cell::Cell::new((0.0, 0.0)) };
    static CORNER: std::cell::Cell<(f64, f64, i32)> = const { std::cell::Cell::new((0.0, 0.0, 0)) };
    static BASE: std::cell::Cell<((i32, i32), f64, i32)> = const { std::cell::Cell::new(((0, 0), 0.0, 0)) };
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (Some(mode), Some(path)) = (a.first(), a.get(1)) else {
        eprintln!("usage: rune-vst3-editor probe|run|auto <path.vst3> [options]");
        std::process::exit(64);
    };
    let cpath = CString::new(path.as_str()).unwrap();
    unsafe { sp_init(log, resized) };
    let opt = |name: &str| a.iter().position(|x| x == name).and_then(|i| a.get(i + 1)).cloned();
    if mode == "probe" {
        let cycles = opt("--cycles").map_or(0, |n| n.parse().unwrap());
        std::process::exit(unsafe { sp_probe(cpath.as_ptr(), cycles) });
    }
    let point = |name: &str| opt(name).map(|v| {
        let p: Vec<f64> = v.split(',').map(|n| n.parse().expect("x,y[,n]")).collect();
        (p[0], p[1], p.get(2).copied().unwrap_or(1.0) as i32)
    });
    let auto = mode == "auto";
    let o = Opts {
        text: point("--text"),
        text2: point("--text2"),
        corner: a.iter().any(|x| x == "--corner"),
        cycles: opt("--cycles").map_or(100, |n| n.parse().unwrap()),
        quit_attached: a.iter().any(|x| x == "--quit-attached"),
        fake: path == "fake",
        wait: !a.iter().any(|x| x == "--no-wait"),
        nudge: !a.iter().any(|x| x == "--no-events"),
        linger: opt("--linger").map_or(0.0, |n| n.parse().unwrap()),
        part: opt("--part").unwrap_or("all".into()),
        place: opt("--place").map_or((0, 0), |v| { let (x, y) = v.split_once(',').expect("x,y"); (x.parse().unwrap(), y.parse().unwrap()) }),
    };
    let name = std::path::Path::new(path).file_stem().unwrap().to_string_lossy().replace(' ', "-");
    let steps = if auto { script(o) } else { VecDeque::from([Step(0.8, Box::new(|s: &mut S, _: &mut Tx| attach(s)) as Act)]) };
    let pause_covered = auto && matches!(opt("--part").as_deref(), None | Some("shape" | "input"));
    let window = opt("--window").map_or((1180.0, 860.0), |v| { let (w, h) = v.split_once(',').expect("w,h"); (w.parse().unwrap(), h.parse().unwrap()) });
    let spec = AppSpec { on_key: Some(on_key), poll: Some(poll), ..AppSpec::without_init("Rune VST3 editor spike", window, view) };
    let app = App::new_with(spec, move || {
        // After Rune owns NSApplication, before the first frame.
        assert!(unsafe { sp_load(cpath.as_ptr()) }, "plugin did not load");
        S {
            slot: NativeView::new(), editor: (400.0, 300.0), slot_size: None, mounted: true, popover: false, modal: false, glass: false,
            space: 0, keys: vec![], item_clicks: 0, script: steps, next_at: 0.8, name, fails: 0, await_slot: false, pause_covered, stalled: false,
        }
    }).args([]);
    let app = if a.iter().any(|x| x == "--no-capture") { app } else { app.on_key_capture(on_capture) };
    APP.with(|h| *h.borrow_mut() = Some(app.handle()));
    let app = if a.iter().any(|x| x == "--no-quit-hook") { app } else { app.on_quit(on_quit) };
    // Side by side parts must not take the keyboard from the input part.
    let app = if opt("--part").is_some_and(|p| p != "input") { app.accessory() } else { app };
    app.run();
    println!("EXIT  run loop returned");
}
