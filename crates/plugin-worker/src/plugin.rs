//! What the rest of this program needs of a plugin, whatever its format.

#[cfg(target_os = "macos")]
use std::{ffi::c_void, rc::Rc};

use plugins::{Block, Found, Job, Press, Reading, Setting};

use crate::Anything;

/// How large something is that a plugin draws, the way the plugin counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Size {
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// What a plugin has asked for since the last time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Asks {
    /// To be stopped and started again.
    pub(crate) restart: bool,
    /// The list of what can be turned, or the words for it, may have changed.
    pub(crate) settings: bool,
    /// It has something new to remember.
    pub(crate) changed: bool,
    /// A window of another size.
    pub(crate) size: Option<Size>,
    /// The setting that somebody has turned last, by its number.
    pub(crate) touched: Option<u32>,
}

/// The window that a plugin draws in, for the plugin to change.
#[cfg(target_os = "macos")]
pub(crate) trait Pane {
    fn resize(&self, size: Size);
}

/// A plugin on the main thread.
pub(crate) trait Plugin {
    /// The part of it that makes sound, on a thread of its own.
    type Sound: Sound;

    /// Update the permissions between blocks without silencing held notes.
    fn refresh(&mut self, sound: &mut Self::Sound) -> Result<(), Anything>;

    /// A callback can make it unsafe to continue even when the call succeeded.
    fn check(&self) -> Result<(), Anything> {
        Ok(())
    }

    fn found(&self) -> &Found;

    /// Every setting that is there for a musician to turn.
    fn settings(&mut self) -> Vec<Setting>;

    /// Where a setting is now, or what a value of it would be, and what the plugin
    /// calls that. `None` if it has none like that.
    fn read(&mut self, setting: u32, value: Option<f64>) -> Option<Reading>;

    /// Which value of a setting somebody means who has typed this.
    fn understand(&mut self, setting: u32, typed: &str) -> Option<f64>;

    /// Everything that it wants to remember.
    fn save(&mut self) -> Result<Vec<u8>, Anything>;

    /// Go back to what it remembered. That is nothing new to remember.
    fn restore(&mut self, state: &[u8]) -> Result<(), Anything>;

    /// Get ready to make sound. Returns also how many frames late it will be.
    fn start(
        &mut self,
        rate: u32,
        patch: &plugins::Patch,
    ) -> Result<(Self::Sound, u32, plugins::Panel), Anything>;

    fn stop(&mut self, sound: Self::Sound);

    /// Do whatever has come up on this thread.
    fn look_after(&mut self) -> Asks;

    /// Whether it has anything to show, as far as that can be told without
    /// making it.
    fn has_view(&mut self) -> bool;

    /// Make what it draws. Returns how large that is, and whether somebody can
    /// change that.
    #[cfg(target_os = "macos")]
    fn open_view(&mut self) -> Result<(Size, bool), Anything>;

    /// Put it inside a view of the system.
    ///
    /// # Safety
    /// `parent` is a view of the kind that this system has, and stays until
    /// [`Self::close_view`].
    #[cfg(target_os = "macos")]
    #[expect(unsafe_code, reason = "a window can only be passed on that way")]
    unsafe fn attach_view(
        &mut self,
        parent: *mut c_void,
        pane: Rc<dyn Pane>,
    ) -> Result<(), Anything>;

    #[cfg(target_os = "macos")]
    fn view_size(&mut self) -> Option<Size>;

    /// The size nearest to this that it can have.
    #[cfg(target_os = "macos")]
    fn fit_view(&mut self, size: Size) -> Size;

    #[cfg(target_os = "macos")]
    fn resize_view(&mut self, size: Size) -> Result<(), Anything>;

    /// Offer it a key that nothing in its window has used. `false` if it has no
    /// use for that either.
    fn press(&mut self, _: &Press) -> bool {
        false
    }

    fn close_view(&mut self);
}

/// The part of a plugin that makes sound. It is made on the main thread and goes
/// back there in the end, and in between everything happens on one other thread.
pub(crate) trait Sound: Send + 'static {
    /// It has come to the thread that it will play on.
    fn arrive(&mut self) {}

    /// Work on a block. It also says in there whether it can be left alone then, or
    /// that it failed.
    fn play(&mut self, job: Job, block: &mut Block);

    /// The editor closed since the preceding piece.
    fn close_editor(&mut self) {}

    /// Nothing has gone through it for a moment.
    fn idle(&mut self);

    /// It is about to go back.
    fn rest(&mut self);
}

/// The loudest that still counts as silence. It is −120 dB, like in the engine.
const QUIET: f32 = 1e-6;

/// Whether nothing was heard or said in a block, and nobody told anything.
pub(crate) fn is_quiet(frames: usize, block: &Block) -> bool {
    let sides = block.heard.iter().chain(&block.said);
    let mut sides = sides
        .chain(block.keys.iter().flatten())
        .chain(block.outputs.iter().flatten());
    let is_quiet = |side: &Vec<f32>| side[..frames].iter().all(|side| side.abs() <= QUIET);
    block.told.is_empty() && sides.all(is_quiet)
}

/// Silence, for as long as nobody has anything better. It may not last.
pub(crate) fn silence(frames: usize, block: &mut Block) {
    block.rests = false;
    for side in block
        .said
        .iter_mut()
        .chain(block.outputs.iter_mut().flatten())
    {
        side[..frames].fill(0.0);
    }
}

/// The plugin said that it could not do this block. Whoever asked for it decides what
/// comes of that.
pub(crate) fn failure(frames: usize, block: &mut Block) {
    silence(frames, block);
    block.failed = true;
}
