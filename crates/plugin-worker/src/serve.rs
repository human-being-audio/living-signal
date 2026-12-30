//! Does with a plugin what the program that started us says.

use std::{
    io::Write,
    sync::{
        Arc,
        atomic::Ordering::Relaxed,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::Duration,
};

use plugins::{About, Block, Order, Panel, Patch, Report, Setting, Work, send};

use crate::{
    Anything,
    editor::{Editor, settle},
    plugin::{Plugin, Sound},
    thread::{DOZE, Turn, Watch, run},
};

/// How long the main thread waits for something to be said, so that it can also
/// do what the plugin wants.
const PAUSE: Duration = Duration::from_millis(10);

/// The same while somebody looks at it.
const GLANCE: Duration = Duration::from_millis(4);

/// A plugin that has been loaded, and the thread that it makes sound on.
struct Loaded<'a, P: Plugin> {
    plugin: P,
    rate: u32,
    latency: u32,
    patch: Patch,
    positional: bool,
    panel: Panel,
    settings: Vec<Setting>,
    editor: Option<Editor>,
    watch: Arc<Watch>,
    turns: Sender<Turn<P::Sound>>,
    back: Receiver<Option<Box<P::Sound>>>,
    to: &'a mut dyn Write,
}

pub(crate) struct Load<'a> {
    pub rate: u32,
    pub offline: bool,
    pub memory: &'a str,
    pub state: &'a [u8],
    pub patch: Patch,
    pub positional: bool,
}

/// Do as we are told until there is nobody left to do so. `memory` is what the
/// memory for the sound is called. `offline` is an export, which nobody hears.
pub(crate) fn serve<P: Plugin>(
    mut plugin: P,
    load: Load<'_>,
    orders: &Receiver<(Order, Vec<u8>)>,
    to: &mut dyn Write,
) -> Result<(), Anything> {
    let Load {
        rate,
        offline,
        memory,
        state,
        patch,
        positional,
    } = load;
    if !patch.valid(positional) {
        return Err("it cannot use those audio ports".into());
    }
    if !state.is_empty() {
        plugin.restore(state)?;
    }
    let work = Work::open(memory)?;
    let (sound, latency, panel) = plugin.start(rate, &patch)?;
    let Some(ports) = panel.checked(&patch, positional) else {
        plugin.stop(sound);
        return Err("it could not agree on the audio ports".into());
    };
    let block = Block::for_ports(&ports);
    let ((turns, turn), (give, back)) = (channel(), channel());
    let watch = Arc::<Watch>::default();
    let other = Arc::clone(&watch);
    thread::spawn(move || run(work, block, (rate, offline, &other), &turn, &give));
    turns
        .send(Turn::Take(Box::new(sound)))
        .map_err(|_| "it stopped playing")?;
    let mut loaded = Loaded {
        plugin,
        rate,
        latency,
        patch,
        positional,
        panel,
        settings: Vec::new(),
        editor: None,
        watch,
        turns,
        back,
        to,
    };
    let result = loaded.ready().and_then(|()| loaded.obey(orders));
    if let Some(editor) = loaded.editor.take() {
        editor.close(&mut loaded.plugin);
    }
    loaded.stop();
    result
}

impl<P: Plugin> Loaded<'_, P> {
    fn ready(&mut self) -> Result<(), Anything> {
        // A plugin can request different ports as processing starts.
        if self.plugin.look_after().restart {
            self.stop();
            self.start()?;
        }
        let about = About {
            panel: self.panel.clone(),
            found: self.plugin.found().clone(),
            latency: self.latency,
            has_editor: Editor::CAN_BE && self.plugin.has_view(),
            settings: self.plugin.settings(),
        };
        self.plugin.check()?;
        self.settings.clone_from(&about.settings);
        send(&mut self.to, &Report::Ready(Box::new(about)), &[])?;
        Ok(())
    }

    fn describe(&mut self, requested: bool) -> Result<(), Anything> {
        let settings = self.plugin.settings();
        self.plugin.check()?;
        // A changed value by itself is no change to what a setting means.
        for (old, new) in self.settings.iter_mut().zip(&settings) {
            old.now = new.now;
        }
        if requested || self.settings != settings {
            self.settings.clone_from(&settings);
            send(&mut self.to, &Report::Settings(settings), &[])?;
        }
        Ok(())
    }

    /// Have it make sound.
    fn start(&mut self) -> Result<(), Anything> {
        let (sound, latency, panel) = self.plugin.start(self.rate, &self.patch)?;
        // Each connected endpoint must still match the saved song. A
        // CLAP name can change, as can the order of its native ports.
        if panel.checked(&self.patch, self.positional).is_none() || !self.panel.same_pairs(&panel) {
            self.plugin.stop(sound);
            return Err("its audio ports changed. Start the plugin again".into());
        }
        self.panel = panel;
        self.latency = latency;
        self.turns
            .send(Turn::Take(Box::new(sound)))
            .map_err(|_| "it stopped playing")?;
        Ok(())
    }

    fn take_sound(&self, how: Turn<P::Sound>) -> Option<Box<P::Sound>> {
        self.turns.send(how).ok()?;
        self.back.recv().ok().flatten()
    }

    /// A change of permissions can invalidate the running configuration.
    /// Stop it on the processing thread without giving it another block.
    fn resume(&mut self, mut sound: Box<P::Sound>) -> Result<(), Anything> {
        if let Err(why) = self.plugin.refresh(&mut sound) {
            if let Some(old) = self.take_sound(Turn::Retire(sound)) {
                self.plugin.stop(*old);
            }
            return Err(why);
        }
        self.turns
            .send(Turn::Take(sound))
            .map_err(|_| "it stopped playing".into())
    }

    fn stop(&mut self) {
        if let Some(sound) = self.take_sound(Turn::Stop) {
            self.plugin.stop(*sound);
        }
    }

    fn obey(&mut self, orders: &Receiver<(Order, Vec<u8>)>) -> Result<(), Anything> {
        loop {
            // An open window has to be quick, and otherwise orders have to be.
            let (pause, wait) = if self.editor.is_some() {
                (GLANCE, Duration::ZERO)
            } else if self.watch.dozes.load(Relaxed) {
                (Duration::from_millis(1), DOZE)
            } else {
                (Duration::from_millis(1), PAUSE)
            };
            settle(pause, self.editor.as_ref());
            // The processor can finish a block while we wait. Show the
            // controller those changes before answering about its state.
            let request = orders.recv_timeout(wait);
            self.look_after()?;
            let (order, bytes) = match request {
                Ok(said) => said,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
            let went = match order {
                Order::Quit => return Ok(()),
                Order::Save => self.plugin.save().map(|state| (Report::Saved, state)),
                Order::Restore => {
                    // The restored settings can have new permissions. No
                    // block may use a previous list, even on a rejected load.
                    let mut sound = self.take_sound(Turn::Pause).ok_or("it stopped playing")?;
                    sound.close_editor();
                    let went = self.plugin.restore(&bytes);
                    self.resume(sound)?;
                    self.describe(false)?;
                    went.map(|()| (Report::Restored, vec![]))
                }
                Order::Read(settings) => {
                    let read = settings.into_iter();
                    let read = read.map(|(setting, value)| self.plugin.read(setting, value));
                    Ok((Report::Read(read.collect()), vec![]))
                }
                Order::Understand(setting, typed) => {
                    let value = self.plugin.understand(setting, &typed);
                    Ok((Report::Understood(value), vec![]))
                }
                Order::Show { title } => self.show(&title).map(|()| (Report::Shown, vec![])),
                Order::Scan { .. } | Order::Load { .. } => Err("it is busy already".into()),
            };
            self.plugin.check()?;
            let (report, bytes) = went.unwrap_or_else(|why| {
                let why = why.to_string();
                (Report::Failed { why }, vec![])
            });
            send(&mut self.to, &report, &bytes)?;
        }
    }

    fn show(&mut self, title: &str) -> Result<(), Anything> {
        if let Some(editor) = &mut self.editor {
            editor.bring_to_front(title);
        } else {
            self.editor = Some(Editor::open(&mut self.plugin, title)?);
            self.watch.is_shown.store(true, Relaxed);
        }
        Ok(())
    }

    /// Do whatever has come up, here and in the plugin.
    fn look_after(&mut self) -> Result<(), Anything> {
        let asks = self.plugin.look_after();
        self.plugin.check()?;
        if let Some(editor) = &mut self.editor {
            if let Some(size) = asks.size {
                editor.resize(size);
            }
            for press in editor.take_presses() {
                if let Some(report) = unused(press, |key| self.plugin.press(key)) {
                    send(&mut self.to, &report, &[])?;
                }
            }
            if !editor.look_after(&mut self.plugin)
                && let Some(editor) = self.editor.take()
            {
                self.watch.is_shown.store(false, Relaxed);
                self.watch.closed.store(true, Relaxed);
                editor.close(&mut self.plugin);
                send(&mut self.to, &Report::Closed, &[])?;
            }
        }
        if asks.restart {
            let before = self.latency;
            self.stop();
            self.start()?;
            if self.latency != before {
                send(&mut self.to, &Report::Latency(self.latency), &[])?;
            }
        }
        if asks.settings && !asks.restart {
            let sound = self.take_sound(Turn::Pause).ok_or("it stopped playing")?;
            self.resume(sound)?;
        }
        if asks.settings || asks.restart {
            self.describe(asks.settings)?;
        }
        // Without a window nobody can have touched it.
        if let Some(setting) = asks.touched.filter(|_| self.editor.is_some()) {
            send(&mut self.to, &Report::Touched(setting), &[])?;
        }
        if asks.changed {
            send(&mut self.to, &Report::Changed, &[])?;
        }
        Ok(())
    }
}

/// The editor gets one chance to claim the key. Only a single unused
/// key can belong to the song. Never pass a string of text through.
fn unused(press: plugins::Press, used: impl FnOnce(&plugins::Press) -> bool) -> Option<Report> {
    if used(&press) || press.text.chars().count() != 1 {
        return None;
    }
    Some(Report::Pressed(press))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_key_declined_by_the_editor_goes_to_the_host() {
        let key = plugins::Press {
            text: "2".into(),
            command: true,
            shift: true,
        };
        let mut seen = vec![];
        for handled in [true, false] {
            let reply = unused(key.clone(), |press| {
                seen.push(press.clone());
                handled
            });
            assert_eq!(reply, (!handled).then_some(Report::Pressed(key.clone())));
        }
        assert_eq!(seen, [key.clone(), key]);
        for text in ["", "10"] {
            let key = plugins::Press {
                text: text.into(),
                command: false,
                shift: false,
            };
            assert_eq!(unused(key, |_| false), None);
        }
    }
}
