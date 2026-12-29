//! The window that a plugin draws itself in. It is a panel of this process that
//! floats over the program that started it, and leaves that the active one.

#![expect(
    unsafe_code,
    reason = "nobody has written a safe way to a plugin's window"
)]

use std::{
    cell::{Cell, RefCell},
    os::unix::process::parent_id,
    rc::Rc,
    time::{Duration, Instant},
};

use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::Bool,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEvent, NSEventMask,
    NSEventModifierFlags, NSFloatingWindowLevel, NSPanel, NSRunningApplication, NSScreen, NSView,
    NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSSize, NSString};
use plugins::Press;

use crate::{
    Anything,
    plugin::{Pane, Plugin, Size},
};

/// How often to look which program is active.
const OFTEN: Duration = Duration::from_millis(100);

/// The key that steps back.
const ESCAPE: &str = "\u{1b}";

/// What a panel has heard and its plugin has no use for.
#[derive(Debug, Default)]
struct Left {
    presses: RefCell<Vec<Press>>,
    is_done: Cell<bool>,
}

impl Left {
    fn leave(&self, text: String, flags: NSEventModifierFlags, repeat: bool) {
        // The key report carries Command and Shift only. A shortcut
        // using any other modifier must not turn into a plain key.
        if flags.intersects(NSEventModifierFlags::Control | NSEventModifierFlags::Option) {
            return;
        }
        let command = flags.contains(NSEventModifierFlags::Command);
        if text == ESCAPE || (command && text == "w") {
            self.is_done.set(true);
        } else if !repeat {
            self.presses.borrow_mut().push(Press {
                text,
                command,
                shift: flags.contains(NSEventModifierFlags::Shift),
            });
        }
    }
}

define_class!(
    // SAFETY: `NSPanel` can be subclassed, and `Panel` does not implement `Drop`.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "PluginWorkerPanel"]
    #[ivars = Left]
    #[derive(Debug)]
    struct Panel;

    impl Panel {
        /// Nothing in the plugin wanted this key, or it would not have come here.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            self.leave(event);
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> Bool {
            // SAFETY: that is what it is declared as.
            let used: bool = unsafe { msg_send![super(self), performKeyEquivalent: event] };
            if used || !event.modifierFlags().contains(NSEventModifierFlags::Command) {
                return used.into();
            }
            self.leave(event);
            Bool::YES
        }

        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> Bool {
            Bool::YES
        }
    }
);

impl Panel {
    fn new(marker: MainThreadMarker, size: NSSize, can_resize: bool) -> Retained<Self> {
        let mut style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::NonactivatingPanel;
        if can_resize {
            style |= NSWindowStyleMask::Resizable;
        }
        let this = Self::alloc(marker).set_ivars(Left::default());
        // SAFETY: that is how a panel is made.
        let panel: Retained<Self> = unsafe {
            msg_send![
                super(this),
                initWithContentRect: NSRect::new(NSPoint::ZERO, size),
                styleMask: style,
                backing: NSBackingStoreType::Buffered,
                defer: false,
            ]
        };
        // SAFETY: only we hold on to it, so it would be freed twice otherwise.
        unsafe {
            panel.setReleasedWhenClosed(false);
        }
        panel.setLevel(NSFloatingWindowLevel);
        // It is hidden by who is active, which this process never is.
        panel.setHidesOnDeactivate(false);
        panel
    }

    /// Pass a key on to the program that this belongs to.
    fn leave(&self, event: &NSEvent) {
        let text = event.charactersIgnoringModifiers();
        let text = text.map_or_default(|text| text.to_string());
        self.ivars()
            .leave(text, event.modifierFlags(), event.isARepeat());
    }
}

/// The window as the plugin sees it, which can change it from inside its own code.
#[derive(Debug)]
struct Frame {
    panel: Retained<Panel>,
    size: Cell<Size>,
    /// How many points one of the plugin's is. It should be 1, but Vital counts
    /// the pixels of the screen.
    unit: Cell<f64>,
}

pub(crate) struct Editor {
    app: Retained<NSApplication>,
    frame: Rc<Frame>,
    can_resize: bool,
    /// Another program is active, so it is out of the way.
    is_away: bool,
    /// When that was last looked at.
    looked: Instant,
}

/// In points, if one of the plugin's is this many.
fn points(size: Size, unit: f64) -> NSSize {
    NSSize::new(f64::from(size.width) * unit, f64::from(size.height) * unit)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a window is never that large"
)]
fn whole(size: NSSize, unit: f64) -> Size {
    Size {
        width: (size.width / unit).round() as u32,
        height: (size.height / unit).round() as u32,
    }
}

impl Frame {
    fn inside(&self) -> NSSize {
        self.panel.contentRectForFrameRect(self.panel.frame()).size
    }
}

impl Pane for Frame {
    fn resize(&self, size: Size) {
        self.size.set(size);
        let unit = self.unit.get();
        if whole(self.inside(), unit) != size {
            self.panel.setContentSize(points(size, unit));
        }
        // It may have been put in place while the window was larger.
        let (inside, view) = (self.inside(), self.panel.contentView());
        for part in view.iter().flat_map(|view| view.subviews()) {
            let is = part.frame();
            let near = |one: f64, other: f64| (one - other).abs() < 1.0;
            let fills = near(is.size.width, inside.width) && near(is.size.height, inside.height);
            if fills && is.origin != NSPoint::ZERO {
                part.setFrameOrigin(NSPoint::ZERO);
            }
        }
    }
}

impl Editor {
    /// Whether this system can show any.
    pub(crate) const CAN_BE: bool = true;

    pub(crate) fn open<P: Plugin>(plugin: &mut P, title: &str) -> Result<Self, Anything> {
        let marker = MainThreadMarker::new().ok_or("there is no screen")?;
        let app = NSApplication::sharedApplication(marker);
        // It has no menus and no place in the Dock.
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
        let (size, can_resize) = plugin.open_view()?;
        let panel = Panel::new(marker, points(size, 1.0), can_resize);
        let place = NSRect::new(NSPoint::ZERO, points(size, 1.0));
        let view = NSView::initWithFrame(NSView::alloc(marker), place);
        panel.setContentView(Some(&view));
        let frame = Rc::new(Frame {
            panel,
            size: Cell::new(size),
            unit: Cell::new(1.0),
        });
        let parent = Retained::as_ptr(&view).cast_mut().cast();
        // SAFETY: the panel keeps the view for as long as there is an editor, and
        // that closes the plugin's view before it goes.
        if let Err(error) = unsafe { plugin.attach_view(parent, Rc::clone(&frame) as _) } {
            plugin.close_view();
            return Err(error);
        }
        let mut editor = Self {
            app,
            frame,
            can_resize,
            is_away: false,
            looked: Instant::now(),
        };
        // Some only know how large they are once they are inside.
        let frame = &*editor.frame;
        let size = plugin.view_size().unwrap_or(frame.size.get());
        let screen = frame.panel.backingScaleFactor();
        let is_in_pixels = view.subviews().iter().any(|part| {
            let is = part.frame().size;
            let wide = (is.width * screen - f64::from(size.width)).abs();
            let high = (is.height * screen - f64::from(size.height)).abs();
            screen > 1.0 && wide <= screen && high <= screen
        });
        if is_in_pixels {
            frame.unit.set(1.0 / screen);
        }
        frame.resize(size);
        if let Some(fits) = editor.fits_on_screen(marker, size) {
            editor.pull(plugin, fits);
        }
        editor.frame.panel.center();
        editor.bring_to_front(title);
        Ok(editor)
    }

    pub(crate) fn bring_to_front(&mut self, title: &str) {
        let panel = &self.frame.panel;
        panel.setTitle(&NSString::from_str(title));
        panel.orderFrontRegardless();
        panel.makeKeyWindow();
        self.is_away = false;
    }

    /// The plugin wants to be this large.
    pub(crate) fn resize(&self, size: Size) {
        self.frame.resize(size);
    }

    /// A size of the same shape that fits, if this doesn't.
    fn fits_on_screen(&self, marker: MainThreadMarker, size: Size) -> Option<Size> {
        let screen = NSScreen::mainScreen(marker)?.visibleFrame();
        let unit = self.frame.unit.get();
        let room = self.frame.panel.contentRectForFrameRect(screen).size;
        let wants = points(size, unit);
        let share = (room.width / wants.width).min(room.height / wants.height);
        let part = NSSize::new(wants.width * share, wants.height * share);
        (share < 1.0 && self.can_resize).then(|| whole(part, unit))
    }

    /// Somebody wants it to be this large. It stays as it was if the plugin won't
    /// have it.
    fn pull<P: Plugin>(&self, plugin: &mut P, size: Size) {
        let (before, fits) = (self.frame.size.get(), plugin.fit_view(size));
        let went = plugin.resize_view(fits);
        self.frame.resize(if went.is_ok() { fits } else { before });
    }

    /// Do whatever has come up. `false` once somebody has closed it.
    pub(crate) fn look_after<P: Plugin>(&mut self, plugin: &mut P) -> bool {
        let panel = &self.frame.panel;
        let is_closed = !self.is_away && !panel.isVisible();
        if is_closed || panel.ivars().is_done.get() {
            return false;
        }
        if self.looked.elapsed() > OFTEN {
            self.looked = Instant::now();
            match (self.is_away, is_ours()) {
                (true, true) => panel.orderFrontRegardless(),
                (false, false) => panel.orderOut(None),
                _ => self.is_away = !self.is_away,
            }
            self.is_away = !self.is_away;
        }
        let pulled = whole(self.frame.inside(), self.frame.unit.get());
        if self.can_resize && pulled != self.frame.size.get() {
            self.pull(plugin, pulled);
        }
        true
    }

    /// The keys that the plugin had no use for.
    pub(crate) fn take_presses(&self) -> Vec<Press> {
        self.frame.panel.ivars().presses.take()
    }

    pub(crate) fn close<P: Plugin>(self, plugin: &mut P) {
        plugin.close_view();
        self.frame.panel.close();
    }
}

/// Whether the active program is the one that started this, this one, or one that
/// it has started for another plugin.
fn is_ours() -> bool {
    let Some(front) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
        return true;
    };
    let is = |process: u32| i64::from(front.processIdentifier()) == i64::from(process);
    let file = |app: &NSRunningApplication| app.executableURL()?.path();
    is(parent_id())
        || is(std::process::id())
        || file(&front) == file(&NSRunningApplication::currentApplication())
}

/// Let the system run whatever is due on this thread for a moment. Many plugins
/// keep their own time that way.
pub(crate) fn settle(longest: Duration, editor: Option<&Editor>) {
    use core_foundation::runloop::{CFRunLoop, kCFRunLoopDefaultMode};
    autoreleasepool(|_| {
        // Starting AppKit after saying Ready can use up a whole save
        // deadline. Only the editor needs it. Always run the timers.
        let Some(editor) = editor else {
            // SAFETY: it is set before the program starts, and never changes.
            let mode = unsafe { kCFRunLoopDefaultMode };
            CFRunLoop::run_in_mode(mode, longest, false);
            return;
        };
        // SAFETY: the same.
        let mode = unsafe { NSDefaultRunLoopMode };
        let app = &editor.app;
        let mut until = NSDate::dateWithTimeIntervalSinceNow(longest.as_secs_f64());
        while let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::Any,
            Some(&until),
            mode,
            true,
        ) {
            app.sendEvent(&event);
            until = NSDate::distantPast();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use NSEventModifierFlags as Flags;

    #[test]
    fn a_chord_or_a_repeat_cannot_become_a_scene_key() {
        let heard = Left::default();
        heard.leave("1".into(), Flags::Control, false);
        heard.leave("2".into(), Flags::Option | Flags::Command, false);
        heard.leave(" ".into(), Flags::empty(), true);
        heard.leave("l".into(), Flags::empty(), false);
        heard.leave("2".into(), Flags::Command | Flags::Shift, false);
        assert_eq!(
            heard.presses.take(),
            [
                Press {
                    text: "l".into(),
                    command: false,
                    shift: false
                },
                Press {
                    text: "2".into(),
                    command: true,
                    shift: true
                },
            ]
        );
        assert!(!heard.is_done.get());
        heard.leave("w".into(), Flags::Command, false);
        assert!(heard.is_done.get());
        assert_eq!(heard.presses.take(), []);
    }
}
