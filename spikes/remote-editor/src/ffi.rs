//! Declarations for `shim.mm` and `remote.mm`. Every call is main thread only.
#![allow(dead_code)]
use std::ffi::{c_char, c_void};

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct SpGeometry {
    pub clip: [f64; 4],
    pub container: [f64; 4],
    pub fill: [f64; 4],
    pub parent: [f64; 4],
    pub plug: [f64; 4],
    pub visible: [f64; 4],
    pub backing: f64,
    pub plug_views: i32,
    pub in_window: i32,
    pub hidden: i32,
}

unsafe extern "C" {
    pub fn sp_init(log: extern "C" fn(*const c_char), resized: extern "C" fn(i32, i32));
    pub fn sp_unload();
    pub fn sp_fake_ask(w: i32, h: i32);
    pub fn sp_pad_keys() -> i32;
    pub fn sp_passed_up() -> i32;
    pub fn sp_load(path: *const c_char) -> bool;
    pub fn sp_probe(path: *const c_char, cycles: i32) -> i32;
    pub fn sp_detach() -> bool;
    pub fn sp_nudge();
    pub fn sp_covered() -> bool;
    pub fn sp_defer(op: i32, container: *mut c_void);
    pub fn sp_attached() -> bool;
    pub fn sp_resize_counts(out: *mut i32);
    pub fn sp_view_size(w: *mut i32, h: *mut i32, can: *mut bool) -> bool;
    pub fn sp_host_resize(w: i32, h: i32, ow: *mut i32, oh: *mut i32) -> bool;
    pub fn sp_geometry(g: *mut SpGeometry) -> bool;
    pub fn sp_dump(max: i32);
    pub fn sp_live(hosts: *mut i32, plugs: *mut i32);
    pub fn sp_footprint_mb() -> f64;
    pub fn sp_stretch_control(container: *mut c_void, out: *mut f64);
    pub fn sp_hit(x: f64, y: f64) -> i32;
    pub fn sp_focus(name: *mut c_char, cap: i32) -> i32;
    pub fn sp_focus_text(out: *mut c_char, cap: i32) -> i32;
    pub fn sp_window_number() -> i32;
    pub fn sp_is_key() -> i32;
    pub fn sp_activate();
    pub fn sp_place(dx: i32, dy: i32);
    pub fn sp_displays(out: *mut c_char, cap: i32) -> i32;
    pub fn sp_mouse(kind: i32, x: f64, y: f64, clicks: i32);
    pub fn sp_key(chars: *const c_char, code: u16, flags: u32);
    pub fn sp_plug_key_down(ch: u16, code: i16, mods: i16) -> i32;
    pub fn sp_wheel(x: f64, y: f64, dy: i32);

    // remote.mm
    pub fn rm_guest(path: *const c_char) -> i32;
    pub fn rm_record(x: f64, y: f64, w: f64, h: f64, secs: f64) -> i32;
    pub fn rm_init(log: extern "C" fn(*const c_char), event: extern "C" fn(i32, i32, i32));
    pub fn rm_start(path: *const c_char) -> bool;
    pub fn rm_mount(container: *mut c_void);
    pub fn rm_attach();
    pub fn rm_detach();
    pub fn rm_waiting() -> bool;
    pub fn rm_host_resize(w: i32, h: i32);
    pub fn rm_fake_ask(w: i32, h: i32);
    pub fn rm_click_menu(x: i32, y: i32);
    pub fn rm_close_windows();
    pub fn rm_front() -> i32;
    pub fn rm_hang(ms: i32);
    pub fn rm_signal(s: i32);
    pub fn rm_pid() -> i32;
    pub fn rm_stuck() -> bool;
    pub fn rm_stop();
    pub fn rm_state(out: *mut c_char, cap: i32) -> bool;
    pub fn rm_geometry(g: *mut RmGeometry);
    pub fn rm_hit(x: f64, y: f64) -> i32;
    pub fn rm_counts(n: *mut i32, key: *mut f64, mouse: *mut f64, queue: *mut f64, tick: *mut f64);
    pub fn rm_marker(x: f64, y: f64, w: f64, h: f64);
    pub fn rm_sweep(x0: f64, y0: f64, dx: f64, dy: f64, secs: f64, turns: i32);
    pub fn rm_pointer(x: f64, y: f64);
    pub fn rm_screen_rect(x: f64, y: f64, w: f64, h: f64, out: *mut f64);
}

#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
pub struct RmGeometry {
    pub clip: [f64; 4],
    pub container: [f64; 4],
    pub slot: [f64; 4],
    pub editor: [f64; 4],
    pub visible: [f64; 4],
    pub in_window: i32,
    pub hidden: i32,
    pub has_picture: i32,
}
