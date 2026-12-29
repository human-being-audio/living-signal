use crate::{
    Window,
    window::{poll, press, press_first, view},
};
use rune::{App, AppSpec};

/// The whole program, for a window or for a test.
pub fn app(start: impl FnOnce() -> Window + 'static) -> App<Window> {
    let spec = AppSpec {
        on_key: Some(press),
        poll: Some(poll),
        // A pad can be touched while nothing moves.
        setup: Some(|window, wake| window.studio.controller().when_touched(wake)),
        // The transport fits, with the buttons that macOS puts in front of it.
        min_size: Some((1064.0, 320.0)),
        ..AppSpec::without_init("Untitled", (1100.0, 640.0), view)
    };
    App::new_with(spec, start)
        .on_key_capture(press_first)
        // The song fades out, and what is not saved is there the next time.
        .on_quit(|window, _| window.studio.close())
}
