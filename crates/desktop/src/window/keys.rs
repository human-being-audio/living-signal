//! Commands shared across the window.

use rune::{Key, KeyEvent, Tx};
use studio::{Command, Gesture};
use timing::Quarters;

use super::{Showing, Stage, Window, begin_anew, open, save};

fn device_keys(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> Option<bool> {
    if !window.typing_knob() && key.is_command('a') && key.mods.shift {
        if !tx.key_repeat() {
            crate::automation::open(window, tx);
        }
        return Some(true);
    }
    if !window.typing_knob()
        && let Key::Text(letter) = &key.key
    {
        return Some(crate::automation::transport_key(window, letter, tx));
    }
    if key.is_command('z') {
        window.close_controls();
        // Leave this key to the same Undo and Redo as the rest of the song.
        return None;
    }
    Some(matches!(key.key, Key::Command(_)))
}

fn menu_keys(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> Option<bool> {
    if let Some(menu) = &mut window.gestures.popup {
        // Space belongs to transport. The popup keeps Return and the arrows.
        if matches!(&key.key, Key::Text(letter) if letter == " ") && !key.mods.cmd {
            menu.transport = Some((window.studio.undo_step(), window.studio.redo_step()));
            return Some(crate::automation::transport_key(window, " ", tx));
        }
        return Some(false);
    }
    if crate::comparison::key(window, key) {
        return Some(true);
    }
    if matches!(window.menu, Some(super::Menu::Automation(_))) {
        return Some(crate::automation::keys(window, key, tx));
    }
    if let Some(super::Menu::Racks(page)) = window.menu {
        use crate::devices::racks::{Page, View};
        if matches!(page, Page::Macros(View::Knobs(_))) {
            return device_keys(window, key, tx);
        }
        if key.is_command('z') && !page.typing() {
            crate::devices::racks::close(window, tx);
        } else {
            return Some(crate::devices::racks::keys(window, page, key, tx));
        }
    }
    if matches!(window.menu, Some(super::Menu::Connections(_))) {
        if key.is_command('z') {
            crate::devices::ports::close(window, tx);
        } else {
            return Some(crate::devices::ports::keys(window, key, tx));
        }
    }
    if matches!(window.menu, Some(super::Menu::Controls(_))) {
        return device_keys(window, key, tx);
    }
    None
}

/// Keys that work wherever the focus is.
pub(crate) fn press_first(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(done) = menu_keys(window, key, tx) {
        return done;
    }
    if window.comp.is_some() {
        return crate::comping::keys(window, key, tx);
    }
    if window.sampler.is_some() {
        return crate::sampler::keys(window, key, tx);
    }
    if window.browser.open {
        return crate::finding::keys(window, key, tx);
    }
    if window.arranged.slicing.is_some() || window.arranged.pads.is_some() {
        return crate::arrangement::slicing::keys(window, key, tx);
    }
    if window.arranged.crossfade.is_some() {
        if key.is_command('z') {
            crate::arrangement::crossfade::close(window, tx);
        }
        return matches!(key.key, Key::Command(_));
    }
    if window.arranged.transients.is_some() {
        if key.is_command('z') {
            crate::arrangement::transients::close(window, tx);
        }
        return matches!(key.key, Key::Command(_));
    }
    if window.anchors.is_some() {
        if key.is_command('z') {
            crate::anchors::close(window, tx);
            return true;
        }
        return matches!(key.key, Key::Command(_))
            && !['a', 'c', 'v', 'x'].iter().any(|&c| key.is_command(c));
    }
    if window.sound_edits.is_some() {
        if key.is_command('z') {
            crate::sound_edits::close(window, tx);
        }
        return matches!(key.key, Key::Command(_));
    }
    if window
        .open
        .as_ref()
        .is_some_and(|open| open.timing.is_some())
        && matches!(key.key, Key::Command(_))
    {
        if key.is_command('z') {
            crate::notes::quantize::close(window, tx);
        }
        return true;
    }
    if crate::notes::detail::shortcut(window, key, tx)
        || crate::library::shortcut(window, key, tx)
        || (!crate::library::focused(window, tx) && crate::notes::layout::shortcut(window, key, tx))
    {
        return true;
    }
    let used = commands(window, key, tx);
    // Rune can commit this edit before the next key in the same frame.
    window.keep_library_focus(tx);
    used
}

fn commands(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    let typing =
        window.naming.is_on() || window.is_searching() || crate::library::typing(window, tx);
    let editing = !typing && !window.typing_units() && !crate::library::focused(window, tx);
    if key.is_command('k') && !key.mods.shift && editing {
        if !tx.key_repeat() {
            crate::comping::shortcut(window, tx);
        }
    } else if key.is_command('a') && key.mods.shift && editing {
        if !tx.key_repeat() {
            crate::automation::open(window, tx);
        }
    } else if key.is_command('f') && !key.mods.shift && !typing {
        if !tx.key_repeat() {
            crate::finding::open(window, tx);
        }
    } else if key.is_command('p') && key.mods.shift && editing {
        if !tx.key_repeat() {
            crate::arrangement::slicing::open_pads(window, tx);
        }
    } else if key.is_command('z') && !typing {
        let before = window.studio.undo_step();
        window.act(if key.mods.shift {
            Command::Redo
        } else {
            Command::Undo
        });
        window.keep_roll_focus(before, tx);
    } else if key.is_command('s') {
        save(window, tx, key.mods.shift);
    } else if key.is_command('n') {
        begin_anew(window);
    } else if key.is_command('o') {
        open(window, tx);
    } else if key.is_command('4') && editing {
        if !tx.key_repeat() {
            window.edit_grid.toggle();
        }
    } else if key.is_command('1') {
        window.change_view(Showing::Launcher, tx);
    } else if key.is_command('2') {
        window.change_view(Showing::Arrangement, tx);
    } else if key.key == Key::Text(" ".into()) && !key.mods.cmd && !typing && !window.typing_units()
    {
        // It would press whatever has the focus otherwise.
        if !tx.key_repeat() {
            window.act(Command::PlayOrStop);
        }
    } else {
        return false;
    }
    true
}

/// Keys that nothing with the focus has used.
pub(crate) fn press(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    let used = song_key(window, key, tx);
    window.keep_library_focus(tx);
    used
}

fn covered(window: &Window) -> bool {
    window.gestures.popup.is_some()
        || window.comp.is_some()
        || window.sampler.is_some()
        || window.browser.open
        || matches!(
            window.menu,
            Some(
                super::Menu::Controls(_)
                    | super::Menu::Automation(_)
                    | super::Menu::Connections(_)
                    | super::Menu::Racks(_)
            )
        )
        || window.arranged.crossfade.is_some()
        || window.sound_edits.is_some()
        || window.anchors.is_some()
        || window.arranged.transients.is_some()
        || window.arranged.slicing.is_some()
        || window.arranged.pads.is_some()
        || window
            .open
            .as_ref()
            .is_some_and(|open| open.timing.is_some())
}

pub(super) fn editor_blocked(window: &Window) -> bool {
    window.menu.is_some()
        || covered(window)
        || window.stage != Stage::Play
        || window.naming.is_on()
        || window.typing_units()
}

/// A key declined by another window cannot stand in for typing, a
/// menu choice or a general command. The browser can keep its focus.
pub(super) fn from_editor(window: &mut Window, key: &studio::Press, was_blocked: bool) -> bool {
    if !key.command && key.text == " " {
        if let Some(menu) = &mut window.gestures.popup {
            menu.transport = Some((window.studio.undo_step(), window.studio.redo_step()));
        }
        window.act(Command::PlayOrStop);
        return true;
    }
    if key.shift || was_blocked || editor_blocked(window) {
        return false;
    }
    match (key.command, key.text.as_bytes()) {
        (true, b"1") => window.show(Showing::Launcher),
        (true, b"2") => window.show(Showing::Arrangement),
        (false, [b'0'..=b'9' | b'a' | b'b' | b'l' | b'm']) => {
            return perform(window, &key.text, true);
        }
        _ => return false,
    }
    true
}

fn song_key(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    if covered(window) {
        return false;
    }
    // Let the focused control and global transport have the first turn.
    // An unused key in the browser must never edit a selection behind it.
    if crate::library::focused(window, tx) {
        if key.key == Key::Escape && !tx.key_repeat() {
            crate::library::close(window, tx);
        }
        return true;
    }
    // Holding an arrow down keeps moving notes.
    let before = window.studio.undo_step();
    let on_clips = !window.arranged.selected.is_empty();
    if window.stage != Stage::Map
        && ((on_clips && window.press_on_clips(key, tx))
            || crate::notes::actions::press(window, key, tx, false)
            || window.press_on_notes(key)
            || (window.showing == Showing::Arrangement && window.press_on_clips(key, tx)))
    {
        window.keep_roll_focus(before, tx);
        return true;
    }
    if tx.key_repeat() {
        return false;
    }
    match &key.key {
        Key::Escape if window.buffers.is_some() => {
            window.show_latency(false);
            tx.focus("latency", true);
        }
        Key::Escape if window.takes.is_open() => window.switch_takes(false, tx),
        Key::Escape if window.studio.learning().is_some() => window.act(Command::Learn(None)),
        Key::Escape if window.stage != Stage::Play => window.set_stage(Stage::Play),
        Key::Delete | Key::Backspace if window.studio.learning().is_some() => {
            if let Some(does) = window.studio.learning() {
                window.act(Command::Learn(None));
                window.act(Command::Unmap(does));
            }
        }
        Key::Home => window.act(Command::StartAt(Quarters::ZERO)),
        Key::Escape if window.chain.is_some() => window.close_chain(tx),
        Key::Escape if window.studio.problem().is_some() || window.studio.exported().is_some() => {
            window.act(Command::Dismiss);
        }
        Key::Text(text) => {
            let return_control =
                !window.typing_units() && !window.naming.is_on() && !window.is_searching();
            return perform(window, text, return_control);
        }
        _ => return false,
    }
    true
}

fn perform(window: &mut Window, text: &str, return_control: bool) -> bool {
    match text {
        "0" => window.act(Command::Perform(Gesture::StopAll)),
        "a" if return_control => {
            window.act(Command::Return(None));
        }
        "b" => window.act(Command::Perform(Gesture::BackToArrangement(None))),
        "l" => window.switch_loop(),
        "m" => window.switch_metronome(),
        digit => {
            let row = digit.parse::<usize>().ok();
            let Some(row) = row.and_then(|row| row.checked_sub(1)) else {
                return false;
            };
            window.act(Command::Perform(Gesture::LaunchScene(row)));
        }
    }
    true
}
