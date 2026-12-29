//! Throwaway spike: can a VST3 editor sit inline in a Rune window while the plugin runs elsewhere?
//! `run <vst3>|fake`            open it and leave it to you
//! `auto <vst3>|fake [opts]`    run the scripted checks, print results, quit
//! `guest`, `record`            the plugin process and the frame recorder; started by the others
//!    --part p           shape, input, windows, drag, fail, cycles (default: all but drag and cycles)
//!    --in-process       load the plugin in this process instead: the baseline for `drag`
//!    --text x,y[,n]     click n times there (editor points) to focus a text field
//!    --knob x,y         a control to drag up and down in `drag`
//!    --menu x,y         something that opens a pop-up menu
//!    --tour x,y[,n];..  part `tour`: click these in turn, capture the window and any window the
//!                       plugin opens after each, then close what is open
//!    --corner           drag the editor's bottom-right corner so the plugin asks for a new size
//!    --cycles n         open and close cycles (default 30)
//!    --pace x           slow the cycles down x times
//!    --place x,y  --window w,h
mod ffi;

use ffi::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rune::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ffi::{CStr, CString, c_char, c_void};

const BAR: f32 = 44.0;
const PAD: f32 = 24.0;
const LEAD: f32 = 40.0;
/// Editor origin in window points while the rack is unscrolled.
const EX: f64 = PAD as f64;
const EY: f64 = (BAR + PAD + LEAD + PAD) as f64;

#[derive(PartialEq, Clone, Copy, Debug)]
enum Plugin { Starting, Running, Stuck, Stopped }

struct S {
    slot: NativeView,
    editor: (f32, f32),
    slot_size: Option<(f32, f32)>,
    mounted: bool,
    popover: bool,
    plugin: Plugin,
    space: u32,
    keys: Vec<String>,
    script: VecDeque<Step>,
    next_at: f64,
    name: String,
    path: CString,
    fails: u32,
    inproc: bool,
    recorder: Option<std::process::Child>,
}
type Act = Box<dyn FnOnce(&mut S, &mut Tx)>;
struct Step(f64, Act);

thread_local! {
    static APP: RefCell<Option<AppHandle<S>>> = const { RefCell::new(None) };
    static A: Cell<f64> = const { Cell::new(0.0) };
    static B: Cell<f64> = const { Cell::new(0.0) };
    static FIRST: Cell<(f64, f64)> = const { Cell::new((0.0, 0.0)) };
}

extern "C" fn log(s: *const c_char) {
    println!("  plug  {}", unsafe { CStr::from_ptr(s) }.to_string_lossy());
}
fn later(f: impl FnOnce(&mut S) + Send + 'static) {
    APP.with(|a| if let Some(a) = &*a.borrow() { a.update(move |s: &mut S, _| f(s)) });
}
extern "C" fn resized(w: i32, h: i32) {
    later(move |s| s.editor = (w as f32, h as f32));
}
extern "C" fn event(what: i32, a: i32, b: i32) {
    println!("  host  {}", match what {
        1 => format!("plugin process ready, loaded={a}"),
        2 => format!("editor is now {a}x{b}"),
        3 => format!("plugin process gone, signal {a} exit {b}"),
        _ => format!("plugin {}", if a == 1 { "not responding" } else { "responding again" }),
    });
    later(move |s| match what {
        1 => { s.plugin = Plugin::Running; unsafe { rm_attach() } }
        2 => s.editor = (a as f32, b as f32),
        3 => s.plugin = Plugin::Stopped,
        _ => s.plugin = if a == 1 { Plugin::Stuck } else { Plugin::Running },
    });
}

fn button(key: &'static str, label: &'static str, f: impl Fn(&mut S, &mut Tx) + 'static) -> El {
    row().key(key).role("button").label(label).hit().h(26.0).px(10.0).items_center().radius(5.0)
        .fill(oklch(0.36, 0.0, 0.0)).on_press(f)
        .child(text(label).font(TextStyle::new(12.0, 500.0)).color(Color::WHITE))
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let (w, h) = s.slot_size.unwrap_or(s.editor);
    let mut slot = el().key("slot").size(w, h).fill(oklch(0.30, 0.05, 250.0));
    if s.mounted {
        slot = slot.native_view(&s.slot);
    }
    let bar = row().key("bar").w_full().h(BAR).px(12.0).gap(10.0).items_center().fill(oklch(0.25, 0.0, 0.0))
        .child(button("menu", "Menu", |s, _| s.popover = !s.popover))
        .child(button("kill", "Kill plugin", |_, _| unsafe { rm_signal(9) }))
        .child(button("hang", "Hang 3 s", |_, _| unsafe { rm_hang(3000) }))
        .child(button("again", "Restart", |s, _| if s.plugin == Plugin::Stopped {
            s.plugin = Plugin::Starting;
            unsafe { rm_start(s.path.as_ptr()) };
        }))
        .child(text(format!("plugin {:?}   host Space {}   other keys {}", s.plugin, s.space, s.keys.len()))
            .font(TextStyle::new(12.0, 500.0)).color(Color::WHITE));
    let rack = col().w_full().padding(PAD).gap(PAD)
        .child(el().key("lead").w_full().h(LEAD).fill(oklch(0.27, 0.0, 0.0)))
        .child(slot)
        .child(el().key("tail").w_full().h(1600.0).fill(oklch(0.27, 0.0, 0.0)));
    let mut root = col().w_full().h_full().fill(oklch(0.20, 0.0, 0.0)).child(bar)
        .child(col().key("rack").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(rack));
    if s.popover {
        root = root.child(col().key("pop").anchored("menu", Side::Bottom, Align::Start, 8.0).size(240.0, 260.0)
            .radius(12.0).padding(12.0).fill(oklch(0.92, 0.0, 0.0))
            .child(text("Host popover").font(TextStyle::new(14.0, 600.0)).color(Color::BLACK)));
    }
    root
}

/// Space is taken before Rune's own routing, as ../rune-vst3-editor found necessary.
fn on_capture(s: &mut S, e: &KeyEvent, tx: &mut Tx) -> bool {
    let take = e.key == Key::Text(" ".into()) && !tx.text_focused();
    s.space += take as u32;
    take
}
fn on_key(s: &mut S, e: &KeyEvent, _: &mut Tx) -> bool {
    s.keys.push(format!("{:?}", e.key));
    true
}
fn on_quit(s: &mut S, _: &mut Tx) {
    unsafe {
        if s.inproc {
            let ok = !sp_attached() || sp_detach();
            sp_unload();
            println!("QUIT  in process, detached cleanly={ok}");
        } else {
            let pid = rm_pid();
            rm_stop();
            println!("QUIT  plugin process {pid} stopped");
        }
    }
}
fn poll(s: &mut S, now: f64, tx: &mut Tx) -> bool {
    if s.script.is_empty() {
        return false;
    }
    if now < s.next_at {
        tx.wake_at(s.next_at);
        return false;
    }
    // Opening and closing are answered by the plugin process. The step's wait starts from the answer.
    if !s.inproc && unsafe { rm_waiting() } {
        s.next_at = now + s.script[0].0;
        tx.wake_at(now + 0.02);
        return false;
    }
    let Step(_, act) = s.script.pop_front().unwrap();
    act(s, tx);
    if let Some(Step(wait, _)) = s.script.front() {
        s.next_at = now + wait;
        tx.wake_at(s.next_at);
    }
    true
}

//--- Script helpers ---------------------------------------------------------
fn info(what: &str, seen: impl std::fmt::Display) {
    println!("INFO  {what}: {seen}");
}
impl S {
    fn check(&mut self, ok: bool, what: &str, seen: impl std::fmt::Display) {
        // A keyboard result means nothing if another app had the keyboard.
        let void = what.starts_with('3') && !what.contains("menu") && unsafe { sp_is_key() } == 0;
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
        shot_window(unsafe { sp_window_number() } as i64, &format!("{}-{what}", self.name));
    }
    fn reset_keys(&mut self) {
        self.space = 0;
        self.keys.clear();
    }
}
/// Only one window, never the rest of the screen.
fn shot_window(id: i64, name: &str) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/evidence");
    let _ = std::fs::create_dir_all(dir);
    let _ = std::process::Command::new("/usr/sbin/screencapture").args(["-x", "-o", &format!("-l{id}"), &format!("{dir}/{name}.png")]).spawn();
}
fn geo() -> RmGeometry {
    let mut g = RmGeometry::default();
    unsafe { rm_geometry(&mut g) };
    g
}
/// The plugin process's own account of itself.
struct State(HashMap<String, String>);
fn state() -> State {
    let mut b = [0 as c_char; 1500];
    unsafe { rm_state(b.as_mut_ptr(), 1500) };
    let s = unsafe { CStr::from_ptr(b.as_ptr()) }.to_string_lossy().into_owned();
    State(s.split('\t').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect())
}
impl State {
    fn s(&self, k: &str) -> &str { self.0.get(k).map_or("?", |v| v) }
    fn n(&self, k: &str) -> f64 { self.s(k).parse().unwrap_or(-1.0) }
    fn size(&self) -> (f64, f64) { (self.n("w"), self.n("h")) }
}
struct Counts { reclaimed: i32, cursors: i32, cursor: i32, key: [f64; 3], mouse: [f64; 3], queue: [f64; 3], tick: f64 }
fn counts() -> Counts {
    let (mut n, mut key, mut mouse, mut queue, mut tick) = ([0; 4], [0.0; 3], [0.0; 3], [0.0; 3], 0.0);
    unsafe { rm_counts(n.as_mut_ptr(), key.as_mut_ptr(), mouse.as_mut_ptr(), queue.as_mut_ptr(), &mut tick) };
    Counts { reclaimed: n[1], cursors: n[2], cursor: n[3], key, mouse, queue, tick }
}
fn click(x: f64, y: f64, n: i32) {
    for i in 1..=n {
        unsafe { sp_mouse(1, x, y, i); sp_mouse(2, x, y, i) }
    }
}
fn key(c: &str, code: u16) { key_with(c, code, 0) }
fn key_with(c: &str, code: u16, flags: u32) {
    let c = CString::new(c).unwrap();
    unsafe { sp_key(c.as_ptr(), code, flags) }
}
/// What has focus in the host's own window.
fn host_focus() -> String {
    let mut b = [0 as c_char; 128];
    unsafe { sp_focus(b.as_mut_ptr(), 128) };
    unsafe { CStr::from_ptr(b.as_ptr()) }.to_string_lossy().into_owned()
}
/// A point on the editor's left edge that is inside the window, however tall the editor is.
fn edge() -> (f64, f64) {
    let g = geo();
    (EX + 3.0, (EY + g.editor[3] - 3.0).min(g.clip[1] + g.clip[3] - 6.0))
}
fn hit(x: f64, y: f64) -> &'static str {
    ["nothing", "plugin", "host"][unsafe { rm_hit(x, y) } as usize]
}

struct Opts {
    text: Option<(f64, f64, i32)>,
    knob: Option<(f64, f64, i32)>,
    menu: Option<(f64, f64, i32)>,
    tour: Vec<(f64, f64, i32)>,
    corner: bool,
    pace: f64,
    cycles: u32,
    fake: bool,
    inproc: bool,
    part: Option<String>,
}

fn script(o: Opts) -> VecDeque<Step> {
    let mut q: Vec<Step> = Vec::new();
    let part = |p: &str| o.part.as_deref().map_or(p != "drag" && p != "cycles", |x| x.split(',').any(|x| x == p));
    macro_rules! at { ($wait:expr, $f:expr) => { q.push(Step($wait, Box::new($f))) } }
    let fake = o.fake;

    at!(0.2, |_, _| unsafe { sp_activate() });
    if !o.inproc {
        at!(1.5, |s: &mut S, _: &mut Tx| {
            let (st, g) = (state(), geo());
            let (w, h) = st.size();
            s.check(st.s("attached") == "1" && g.has_picture == 1 && g.in_window == 1, "1 editor attached in the plugin process and shown in the slot",
                format!("{w}x{h} {} layer {} plugin pid {} density {}x", st.s("name"), st.s("layer"), unsafe { rm_pid() }, st.s("scale")));
            s.check(g.editor == [0.0, 0.0, w, h] && g.container[2] == w && g.container[3] == h && st.n("plugw") == w && st.n("plugh") == h, "1 shown at its own size",
                format!("slot {:?} plugin view {}x{}", g.editor, st.s("plugw"), st.s("plugh")));
            info("4 resizeView calls", format!("{}, inside attached() {}, of those to a new size {}", st.s("resizes"), st.s("inattach"), st.s("inattachnew")));
            FIRST.set((w, h));
            s.shot("1-attached");
        });
    }
    if part("shape") {
        at!(0.5, |s, _| {
            let (w, h) = FIRST.get();
            s.slot_size = Some((w as f32 + 160.0, h as f32 + 100.0));
        });
        at!(0.6, |s, _| {
            let ((w, h), g) = (FIRST.get(), geo());
            s.check(g.editor == [80.0, 50.0, w, h], "1 larger slot centres it unstretched", format!("{:?}", g.editor));
            s.slot_size = Some((w as f32 - 120.0, h as f32 - 80.0));
        });
        at!(0.6, |s, _| {
            let ((w, h), g) = (FIRST.get(), geo());
            s.check(g.editor == [0.0, 0.0, w, h] && g.container[2] == w - 120.0, "1 smaller slot clips it unstretched", format!("{:?} in {:?}", g.editor, g.container));
            s.check(hit(EX + w - 60.0, EY + 40.0) != "plugin", "1 clipped part takes no clicks", hit(EX + w - 60.0, EY + 40.0));
            s.shot("1-smaller-slot");
        });
        at!(0.4, |s, tx| {
            s.slot_size = None;
            tx.scroll_to_instant("rack", 0.0, 200.0);
        });
        at!(0.6, |s, _| {
            let g = geo();
            s.check(g.clip[1] == BAR as f64 && g.container[1] == -(200.0 - (EY - BAR as f64)), "1 scrolls with the rack and clips at its edge", format!("clip {:?} container {:?}", g.clip, g.container));
            s.check(hit(EX + 60.0, BAR as f64 - 10.0) != "plugin" && hit(EX + 60.0, BAR as f64 + 20.0) == "plugin", "1 clicks stop at the rack edge", hit(EX + 60.0, BAR as f64 + 20.0));
            s.shot("1-scrolled");
        });
        at!(0.4, |_, tx| tx.scroll_to_instant("rack", 0.0, 1400.0));
        at!(0.5, |s, tx| {
            s.check(geo().hidden == 1 && state().s("attached") == "1", "1 scrolled away: hidden and still attached", geo().hidden);
            tx.scroll_to_instant("rack", 0.0, 0.0);
        });
        at!(0.5, |s, _| {
            s.check(geo().hidden == 0, "1 back in view", geo().hidden);
            s.popover = true;
        });
        at!(0.6, |s, _| {
            s.check(hit(60.0, EY + 40.0) != "plugin" && hit(EX + 300.0, EY + 40.0) == "plugin", "1 host popover covers the editor and takes the clicks", hit(60.0, EY + 40.0));
            s.shot("1-popover");
        });
        at!(0.5, |s, _| s.popover = false);
        // 4. Resizes.
        at!(0.5, |s, _| {
            let st = state();
            if st.s("can") != "1" {
                return info("4 host resize", "editor says canResize=false, so not tried");
            }
            let (w, h) = FIRST.get();
            unsafe { rm_host_resize(w as i32 - 90, h as i32 - 60) };
            s.slot_size = None;
        });
        at!(0.7, |s, _| {
            let (st, g) = (state(), geo());
            let (w, h) = st.size();
            if st.s("can") == "1" {
                s.check((w, h) != FIRST.get() && g.editor == [0.0, 0.0, w, h] && g.container[2] == w && st.n("plugw") == w, "4 host resizes it", format!("{:?} -> {w}x{h}, slot {:?}", FIRST.get(), g.editor));
                s.shot("4-host-resized");
            }
        });
        at!(0.5, |_, _| {
            let (w, h) = FIRST.get();
            if state().s("can") == "1" { unsafe { rm_host_resize(w as i32, h as i32) } }
        });
        if fake {
            at!(0.5, |_, _| unsafe { rm_fake_ask(560, 380) });
            at!(0.6, |s, _| {
                let (st, g) = (state(), geo());
                s.check(st.size() == (560.0, 380.0) && g.editor == [0.0, 0.0, 560.0, 380.0] && g.container[2] == 560.0 && st.n("plugw") == 560.0, "4 plugin asks for a new size", format!("{:?}", g.editor));
                s.shot("4-plugin-resized");
            });
            at!(0.5, |_, _| unsafe { rm_fake_ask(640, 420) });
        }
        if o.corner {
            at!(0.5, |_, _| {
                let (w, h) = state().size();
                A.set(state().n("resizes"));
                unsafe { rm_sweep(EX + w - 5.0, EY + h - 5.0, 120.0, 80.0, 0.7, 1) };
            });
            at!(1.2, |s, _| {
                let (st, g) = (state(), geo());
                let (w, h) = st.size();
                s.check(st.n("resizes") > A.get() && w > FIRST.get().0 && g.editor == [0.0, 0.0, w, h] && g.container[2] == w && st.n("plugw") == w, "4 dragging its corner makes the plugin resize itself",
                    format!("{} requests, {:?} -> {w}x{h}, slot {:?}", st.n("resizes") - A.get(), FIRST.get(), g.editor));
                s.shot("4-plugin-resized");
            });
            at!(0.5, |_, _| {
                let (w, h) = state().size();
                unsafe { rm_sweep(EX + w - 5.0, EY + h - 5.0, FIRST.get().0 - w, FIRST.get().1 - h, 0.7, 1) };
            });
            at!(1.2, |_, _| info("4 dragged back to", format!("{:?}, was {:?}", state().size(), FIRST.get())));
        }
    }
    if part("input") {
        at!(0.4, |s, _| {
            unsafe { sp_activate() };
            counts();
            s.reset_keys();
            click(EX - 12.0, EY + 10.0, 1);
        });
        at!(0.4, |_, _| key(" ", 49));
        at!(0.4, |s, _| {
            let n = s.space;
            s.check(n == 1, "3 Space with the host focused reaches the host once", n);
            s.reset_keys();
            click(edge().0, edge().1, 1);
        });
        at!(0.5, |_, _| {
            info("3 focus after clicking the editor's background", format!("host {}, plugin side {}, key timestamps off by up to {} s", host_focus(), state().s("focus"), state().s("stamp")));
            key(" ", 49);
        });
        at!(0.4, |s, _| {
            let (n, c) = (s.space, counts());
            s.check(n == 1 && c.reclaimed == 0, "3 Space with the editor focused comes back to the host once", format!("{n}, there and back in {:.2} ms", c.key[0]));
            s.reset_keys();
            key_with("k", 40, 1 << 20);
        });
        at!(0.4, |s, _| {
            let n = s.keys.iter().filter(|k| k.contains("Command")).count();
            s.check(n == 1, "3 Cmd+K with the editor focused comes back once", format!("{:?}", s.keys));
        });
        if let Some((x, y, n)) = o.text {
            at!(0.4, move |_: &mut S, _: &mut Tx| click(EX + x, EY + y, n));
            at!(0.8, |s: &mut S, _: &mut Tx| {
                let st = state();
                info("3 text field", format!("host focus {}, plugin focus {} text {:?}", host_focus(), st.s("focus"), st.s("text")));
                s.shot("3-text-focused");
                s.reset_keys();
                for (c, k) in [("1", 18), ("2", 19), (" ", 49), ("3", 20)] {
                    key(c, k);
                }
            });
            at!(0.8, |s: &mut S, _: &mut Tx| {
                let st = state();
                let (sp, others) = (s.space, s.keys.len());
                s.check(sp == 0 && others == 0, "3 typing in the field stays in the plugin", format!("host Space {sp}, other keys {others}, field now {:?}, host focus {}, there and back {:.2} ms", st.s("text"), host_focus(), counts().key[0]));
                s.shot("3-text-typed");
                key("\r", 36);
            });
            at!(0.5, |s: &mut S, _: &mut Tx| {
                info("3 after Return", format!("focus {}, host saw {:?}", state().s("focus"), s.keys));
                click(EX - 12.0, EY + 10.0, 1);
            });
            at!(0.4, |s: &mut S, _: &mut Tx| { s.reset_keys(); key(" ", 49); });
            at!(0.4, |s: &mut S, _: &mut Tx| {
                let n = s.space;
                s.check(n == 1, "3 Space after leaving the field reaches the host once", format!("{n}, plugin focus {}", state().s("focus")));
            });
        }
        if fake {
            // Points are from the editor's top left; the double lays out from the bottom.
            at!(0.3, |_, _| click(EX + 80.0, EY + 330.0, 1));
            at!(0.4, |s, _| {
                s.reset_keys();
                A.set(state().n("pad"));
                key("z", 6);
                key(" ", 49);
                key("x", 7);
            });
            at!(0.4, |s, _| {
                let (used, sp) = (state().n("pad") - A.get(), s.space);
                s.check(used == 1.0 && sp == 1 && s.keys.len() == 1, "3 pad that uses z: plugin acts on z only, host gets Space and x once each", format!("pad {used}, host Space {sp}, other {:?}", s.keys));
                click(EX + 220.0, EY + 330.0, 1);
            });
            at!(0.4, |s, _| { s.reset_keys(); A.set(state().n("pad")); key(" ", 49); });
            at!(0.4, |s, _| {
                let (used, sp) = (state().n("pad") - A.get(), s.space);
                s.check(used == 1.0 && sp == 0, "3 pad that uses Space: host does not also act", format!("pad {used}, host Space {sp}"));
                // Wheel, hover and right click on the purple square.
                unsafe { sp_mouse(5, EX + 380.0, EY + 370.0, 0) };
            });
            // Moves that wait together are merged, so send the second one later.
            at!(0.2, |_, _| {
                unsafe {
                    sp_mouse(5, EX + 385.0, EY + 372.0, 0);
                    sp_mouse(3, EX + 380.0, EY + 370.0, 1);
                    sp_mouse(4, EX + 380.0, EY + 370.0, 1);
                    sp_wheel(EX + 380.0, EY + 370.0, 30);
                }
            });
            at!(0.5, |s, _| {
                let (st, c) = (state(), counts());
                s.check(st.s("wheel") == "1" && geo().container[1] == 0.0, "3 wheel over a control that uses it stays in the plugin", format!("plugin used {}, rack at {}", st.s("wheel"), geo().container[1]));
                s.check(st.s("right") == "1", "3 right click reaches the plugin once", st.s("right"));
                s.check(st.s("hover").starts_with("1/2/"), "3 hover reaches the plugin (entered/moved/exited)", st.s("hover"));
                info("3 pointer choices passed to the host", format!("{}, last {}", c.cursors, c.cursor));
                unsafe { sp_mouse(5, EX - 10.0, EY + 370.0, 0) };
            });
        }
        at!(0.4, |_, tx| {
            tx.scroll_to_instant("rack", 0.0, 60.0);
        });
        at!(0.4, |_, _| {
            A.set(geo().clip[1]);
            B.set(state().n("wheel"));
            unsafe { sp_wheel(EX + 60.0, EY - 20.0, -40) };
        });
        at!(0.6, move |s: &mut S, tx: &mut Tx| {
            let moved = A.get() - geo().clip[1] - geo().container[1];
            let what = "3 wheel over a control that ignores it scrolls the rack";
            if fake { s.check(moved != 0.0, what, format!("{moved} points")) } else { info("3 wheel over the editor moved the rack by", moved) }
            tx.scroll_to_instant("rack", 0.0, 0.0);
        });
    }
    if part("windows") {
        if fake {
            // 3. A pop-up menu. Press, slide and release can't be tested with posted events: it does
            // nothing even in an ordinary app. So click to open it, then click an item.
            at!(0.4, |s, _| {
                unsafe { sp_activate() };
                s.reset_keys();
                click(EX + 60.0, EY + 186.0, 1);
            });
            at!(0.7, |s, _| {
                let st = state();
                info("3 menu", format!("open={} plugin windows {} first {} at {},{} {}x{}", st.s("menu"), st.s("windows"), st.s("winclass"), st.s("winx"), st.s("winy"), st.s("winw"), st.s("winh")));
                // Menus read the pointer itself, not the event, so move it too.
                unsafe { rm_pointer(EX + 62.0, EY + 231.0); rm_click_menu(62, 231) };
                s.shot("3-menu-host");
                if st.n("win") > 0.0 { shot_window(st.n("win") as i64, &format!("{}-3-menu", s.name)); }
            });
            // 0.4 s of events, then macOS plays the menu's choice animation before it acts.
            at!(1.4, |s, _| {
                let st = state();
                unsafe { rm_pointer(-1.0, 0.0) };
                s.check(st.s("menus") == "1" && st.s("menu") == "0" && st.s("pick") != "-", "3 pop-up menu opens beside its button and takes a click on an item", format!("opened {}, picked {}", st.s("menus"), st.s("pick")));
                if st.s("menu") == "1" { key("\u{1b}", 53); }
            });
            at!(0.4, |s, _| {
                let n = unsafe { sp_is_key() };
                s.check(n == 1, "3 closing the menu leaves the keyboard with the host", n);
            });
            // 7. Windows and dialogs the plugin opens itself.
            for (what, x) in [("alert", 170.0), ("window", 280.0), ("open", 390.0)] {
                at!(0.4, move |_: &mut S, _: &mut Tx| { unsafe { sp_activate() }; click(EX + x, EY + 186.0, 1) });
                at!(1.4, move |s: &mut S, _: &mut Tx| {
                    let (st, front) = (state(), unsafe { rm_front() == rm_pid() });
                    s.check(st.n("windows") >= 1.0 && st.s("key") == "1" && front, &format!("7 plugin opens its own {what} and it gets the keyboard"), format!("{} {} {}x{} at {},{}; has the keyboard={} plugin process in front={front}", st.s("dialog"), st.s("winclass"), st.s("winw"), st.s("winh"), st.s("winx"), st.s("winy"), st.s("key")));
                    if st.n("win") > 0.0 { shot_window(st.n("win") as i64, &format!("{}-7-{what}", s.name)); }
                    counts();
                });
                at!(0.6, move |s: &mut S, _: &mut Tx| {
                    let t = counts().tick;
                    s.check(t < 60.0 && !unsafe { rm_stuck() }, &format!("7 host keeps running behind the {what}"), format!("longest gap between frames {t:.0} ms, plugin marked stuck={}", unsafe { rm_stuck() }));
                    unsafe { rm_close_windows() }; // the script can't click in the plugin's windows
                });
                at!(0.7, move |s: &mut S, _: &mut Tx| {
                    let (st, key) = (state(), unsafe { sp_is_key() });
                    s.check(st.s("windows") == "0" && key == 1, &format!("7 closing the {what} gives the keyboard back to the host"), format!("{} windows left {} host has the keyboard={key}", st.s("dialog"), st.s("windows")));
                });
            }
        }
        if let Some((x, y, n)) = o.menu {
            at!(0.5, move |_: &mut S, _: &mut Tx| { unsafe { sp_activate() }; click(EX + x, EY + y, n) });
            at!(1.0, |s: &mut S, _: &mut Tx| {
                let st = state();
                info("3 menu", format!("native menu open={} plugin windows {} first {} at {},{} {}x{}", st.s("menu"), st.s("windows"), st.s("winclass"), st.s("winx"), st.s("winy"), st.s("winw"), st.s("winh")));
                s.shot("3-menu-host");
                if st.n("win") > 0.0 { shot_window(st.n("win") as i64, &format!("{}-3-menu", s.name)); }
            });
            at!(0.6, |_: &mut S, _: &mut Tx| key("\u{1b}", 53));
            at!(0.5, |_: &mut S, _: &mut Tx| { let st = state(); info("3 after Escape", format!("menu open={} windows {}", st.s("menu"), st.s("windows"))) });
        }
    }
    if o.part.as_deref() == Some("tour") {
        for (i, (x, y, n)) in o.tour.clone().into_iter().enumerate() {
            at!(0.8, move |_: &mut S, _: &mut Tx| { unsafe { sp_activate() }; click(EX + x, EY + y, n) });
            at!(1.6, move |s: &mut S, _: &mut Tx| {
                let st = state();
                info(&format!("tour {i}: click {x},{y}"), format!("native menu open={} plugin windows {} first {} {}x{} at {},{} has the keyboard={}, plugin process in front={}, host stuck={}",
                    st.s("menu"), st.s("windows"), st.s("winclass"), st.s("winw"), st.s("winh"), st.s("winx"), st.s("winy"), st.s("key"), unsafe { rm_front() == rm_pid() }, unsafe { rm_stuck() }));
                s.shot(&format!("tour-{i}"));
                if st.n("win") > 0.0 { shot_window(st.n("win") as i64, &format!("{}-tour-{i}-window", s.name)); }
            });
        }
        at!(0.6, |_: &mut S, _: &mut Tx| unsafe { rm_close_windows() });
        at!(1.0, |_: &mut S, _: &mut Tx| info("tour end", format!("plugin windows {}, host has the keyboard={}", state().s("windows"), unsafe { sp_is_key() })));
    }
    if part("drag") {
        // 2. What the display showed while a control was dragged.
        let (x, y, dx, dy) = if fake { (EX + 40.0, EY + 250.0, 440.0, 0.0) } else { let k = o.knob.unwrap_or((100.0, 100.0, 1)); (EX + k.0, EY + k.1, 0.0, -90.0) };
        let secs = 4.0;
        let tag = if o.inproc { "in-process" } else { "separate" };
        at!(if o.inproc { 2.0 } else { 0.5 }, move |s: &mut S, _: &mut Tx| {
            unsafe { sp_activate() };
            let mut r = [0.0; 4];
            unsafe {
                if fake {
                    // Green bar in the empty strip above the editor, red bar in the double's own pad.
                    // Without the bar nothing in the host moves, so the plugin has to refresh the screen itself.
                    if std::env::var_os("SPIKE_NO_BAR").is_none() { rm_marker(EX + 20.0, 72.0, 500.0, 30.0) }
                    rm_screen_rect(EX + 20.0, 72.0, 500.0, 340.0, r.as_mut_ptr());
                } else {
                    rm_screen_rect(EX, EY, 1100.0, 560.0, r.as_mut_ptr());
                }
            }
            let out = std::fs::File::create(format!("{}/evidence/{}-2-{tag}.frames", env!("CARGO_MANIFEST_DIR"), s.name)).unwrap();
            s.recorder = std::process::Command::new(std::env::current_exe().unwrap()).arg("record")
                .args(r.iter().map(|v| v.to_string())).arg((secs + 1.5).to_string()).stdout(out).spawn().ok();
        });
        at!(1.2, move |s: &mut S, _: &mut Tx| {
            // If another app or a system prompt is in front, the click is swallowed and nothing drags.
            if unsafe { sp_is_key() } == 0 { println!("VOID  2 the test window is not in front, so this drag means nothing") }
            counts(); if !s.inproc { A.set(state().n("clock")) } unsafe { rm_sweep(x, y, dx, dy, secs, if fake { 5 } else { 4 }) } });
        at!(secs * 0.6, |s, _| {
            // A capture makes the window server redraw, which can hide a frozen picture. So only on request.
            if std::env::var_os("SPIKE_SHOTS").is_none() { return }
            s.shot("2-dragging");
            // The same area as the display shows it, in case the two differ.
            let mut r = [0.0; 4];
            unsafe { rm_screen_rect(EX, EY, 1100.0, 560.0, r.as_mut_ptr()) };
            let at = r.map(|v| format!("{v:.0}")).join(",");
            let _ = std::process::Command::new("/usr/sbin/screencapture").args(["-x", &format!("-R{at}"), &format!("{}/evidence/{}-2-display.png", env!("CARGO_MANIFEST_DIR"), s.name)]).spawn();
        });
        at!(secs * 0.4 + 0.9, move |s: &mut S, _: &mut Tx| {
            let c = counts();
            if let Some(mut r) = s.recorder.take() { let _ = r.wait(); }
            if !s.inproc {
                let st = state();
                info("2 plugin's display clock during the drag", format!("{:.0} ticks a second, macOS says its window is visible={}", (st.n("clock") - A.get()) / (secs + 0.9), st.s("seen")));
            }
            info("2 longest gap between host frames", format!("{tag}: {:.0} ms", c.tick));
            info("2 wait in the host's own event queue", format!("{tag}: median {:.2} ms, worst {:.2} ms, {} events", c.queue[0], c.queue[1], c.queue[2]));
            if c.mouse[2] > 0.0 { info("2 drag events merged because the plugin was busy", state().s("merged")); info("2 from the host's view to the plugin having handled it", format!("{tag}: median {:.2} ms, worst {:.2} ms, {} events", c.mouse[0], c.mouse[1], c.mouse[2])); }
        });
    }
    if part("fail") && !o.inproc {
        // 6. Hang. The real plugins are stopped with a signal, so nothing of theirs is altered.
        at!(0.5, |s, _| {
            unsafe { sp_activate() };
            click(edge().0, edge().1, 1);
            s.reset_keys();
        });
        at!(0.5, move |_: &mut S, _: &mut Tx| {
            counts();
            unsafe { if fake { rm_hang(3000) } else { rm_signal(17) } }
            key(" ", 49);
        });
        at!(0.5, |s, tx| {
            let (n, c) = (s.space, counts());
            s.check(n == 1, "6 Space reaches the host while the plugin hangs", format!("{n}, after {:.0} ms", c.key[0]));
            tx.scroll_to_instant("rack", 0.0, 120.0);
        });
        at!(0.8, |s, _| {
            let (g, p) = (geo(), s.plugin);
            s.check(p == Plugin::Stuck && g.clip[1] == BAR as f64, "6 host notices, says so, and still scrolls", format!("{p:?}, clip {:?}", g.clip));
            s.shot("6-hung");
            key(" ", 49);
        });
        at!(0.4, move |s: &mut S, tx: &mut Tx| {
            let (n, c) = (s.space, counts());
            s.check(n == 2, "6 Space again, now known stuck", format!("{n}, after {:.1} ms", c.key[0]));
            s.check(c.tick < 60.0, "6 host never stalled", format!("longest gap between frames {:.0} ms", c.tick));
            tx.scroll_to_instant("rack", 0.0, 0.0);
            if !fake { unsafe { rm_signal(19) } }
        });
        at!(2.5, |s, _| {
            let (n, st, p) = (s.space, state(), s.plugin);
            s.check(p == Plugin::Running && n == 2, "6 when it recovers, neither Space acts again", format!("{p:?}, host Space {n}, keys the plugin found already taken {}", st.s("lost")));
        });
        // 5. Kill.
        at!(0.3, |s, _| {
            click(edge().0, edge().1, 1);
            s.reset_keys();
            counts();
        });
        at!(0.4, |_, _| unsafe { rm_signal(9) });
        at!(0.6, |s, _| {
            let (g, c, p) = (geo(), counts(), s.plugin);
            s.check(p == Plugin::Stopped && g.has_picture == 0 && unsafe { rm_pid() } == 0, "5 plugin process killed: host runs, slot empty", format!("{p:?}, longest gap between frames {:.0} ms", c.tick));
            s.shot("5-killed");
            key(" ", 49);
        });
        at!(0.4, |s, _| {
            let n = s.space;
            s.check(n == 1, "5 Space still works after the kill", n);
            s.plugin = Plugin::Starting;
            unsafe { rm_start(s.path.as_ptr()) };
        });
    }
    // The restarted plugin takes as long to load as it takes.
    if part("fail") && !o.inproc {
        for _ in 0..60 {
            at!(0.25, |s: &mut S, _: &mut Tx| if s.plugin == Plugin::Running { s.script.retain(|x| x.0 != 0.25) });
        }
        at!(1.2, |s, _| {
            let (st, g) = (state(), geo());
            s.check(st.s("attached") == "1" && g.has_picture == 1, "5 editor opens again in a new process", format!("{:?}", g.editor));
            s.shot("5-restarted");
        });
    }
    if part("cycles") {
        let (inproc, pace) = (o.inproc, o.pace);
        for i in 0..=o.cycles {
            at!(0.12 * pace, move |_: &mut S, _: &mut Tx| {
                if i % 10 == 0 && !inproc { info("4 plugin process footprint", format!("{} MB after {i} cycles", state().s("mb"))) }
                unsafe { if inproc { sp_defer(0, std::ptr::null_mut()) } else { rm_detach() } }
            });
            at!(0.06 * pace, move |s: &mut S, _: &mut Tx| unsafe { if inproc { sp_defer(1, s.container()) } else { rm_attach() } });
        }
        at!(0.8, move |s: &mut S, _: &mut Tx| {
            if inproc {
                return s.check(unsafe { sp_attached() }, "4 still opens after the cycles, in one process", "");
            }
            let (st, g) = (state(), geo());
            s.check(st.s("attached") == "1" && g.has_picture == 1, "4 still opens after the cycles", format!("{:?}", g.editor));
            s.shot("4-after-cycles");
        });
    }
    at!(0.6, |s, tx| {
        println!("DONE  {} failed", s.fails);
        tx.quit();
    });
    q.into()
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let usage = || -> ! { eprintln!("usage: remote-editor run|auto <path.vst3>|fake [options]"); std::process::exit(64) };
    let mode = a.first().cloned().unwrap_or_else(|| usage());
    if mode == "record" {
        let n: Vec<f64> = a[1..].iter().map(|v| v.parse().unwrap()).collect();
        std::process::exit(unsafe { rm_record(n[0], n[1], n[2], n[3], n[4]) });
    }
    let path = a.get(1).cloned().unwrap_or_else(|| usage());
    let cpath = CString::new(path.as_str()).unwrap();
    if mode == "guest" {
        std::process::exit(unsafe { rm_guest(cpath.as_ptr()) });
    }
    let flag = |n: &str| a.iter().any(|x| x == n);
    let opt = |n: &str| a.iter().position(|x| x == n).and_then(|i| a.get(i + 1)).cloned();
    let point = |n: &str| opt(n).map(|v| {
        let p: Vec<f64> = v.split(',').map(|n| n.parse().expect("x,y[,n]")).collect();
        (p[0], p[1], p.get(2).copied().unwrap_or(1.0) as i32)
    });
    let auto = mode == "auto";
    let inproc = flag("--in-process");
    let tour = opt("--tour").map_or(vec![], |v| v.split(';').map(|p| { let p: Vec<f64> = p.split(',').map(|n| n.parse().expect("x,y[,n]")).collect(); (p[0], p[1], p.get(2).copied().unwrap_or(1.0) as i32) }).collect());
    let o = Opts { tour, pace: opt("--pace").map_or(1.0, |v| v.parse().unwrap()), text: point("--text"), knob: point("--knob"), menu: point("--menu"), corner: flag("--corner"),
        cycles: opt("--cycles").map_or(30, |n| n.parse().unwrap()), fake: path == "fake", inproc, part: opt("--part") };
    let place = point("--place");
    let name = std::path::Path::new(&path).file_stem().unwrap().to_string_lossy().replace(' ', "-");
    let window = point("--window").map_or((1180.0, 860.0), |v| (v.0 as f32, v.1 as f32));
    let spec = AppSpec { on_key: Some(on_key), poll: Some(poll), ..AppSpec::without_init("Remote editor spike", window, view) };
    let app = App::new_with(spec, move || {
        unsafe { sp_init(log, resized) };
        let mut steps: VecDeque<Step> = VecDeque::new();
        steps.push_back(Step(0.8, Box::new(move |s: &mut S, _: &mut Tx| unsafe {
            if let Some((x, y, _)) = place { sp_place(x as i32, y as i32) }
            let mut b = [0 as c_char; 256];
            sp_displays(b.as_mut_ptr(), 256);
            info("displays", CStr::from_ptr(b.as_ptr()).to_string_lossy());
            if s.inproc {
                assert!(sp_load(s.path.as_ptr()), "plugin did not load");
                s.plugin = Plugin::Running;
                sp_defer(1, s.container());
            } else {
                rm_init(log, event);
                rm_mount(s.container());
                assert!(rm_start(s.path.as_ptr()), "plugin process did not start");
            }
        })));
        // Wait for it to load, however long that takes, up to 40 s.
        for _ in 0..160 {
            steps.push_back(Step(0.25, Box::new(|s: &mut S, _: &mut Tx| if s.plugin == Plugin::Running { s.script.retain(|x| x.0 != 0.25) })));
        }
        if auto { steps.extend(script(o)) }
        S { slot: NativeView::new(), editor: (400.0, 300.0), slot_size: None, mounted: true, popover: false, plugin: Plugin::Starting,
            space: 0, keys: vec![], script: steps, next_at: 0.8, name, path: cpath, fails: 0, inproc, recorder: None }
    }).args([]);
    let app = app.on_key_capture(on_capture).on_quit(on_quit);
    APP.with(|h| *h.borrow_mut() = Some(app.handle()));
    app.run();
}
