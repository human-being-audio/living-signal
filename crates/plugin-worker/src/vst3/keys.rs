//! Keys, the way that this format names them.

use ::vst3::Steinberg::{
    KeyModifier_::{kCommandKey, kShiftKey},
    VirtualKeyCodes,
    VirtualKeyCodes_::{
        KEY_BACK, KEY_DELETE, KEY_DOWN, KEY_END, KEY_HOME, KEY_LEFT, KEY_RETURN, KEY_RIGHT,
        KEY_SPACE, KEY_TAB, KEY_UP,
    },
};
use plugins::Press;

/// What macOS says for keys without a letter, and what they are called here.
const NAMED: [(char, VirtualKeyCodes); 12] = [
    ('\u{8}', KEY_BACK),
    ('\u{7f}', KEY_BACK),
    ('\t', KEY_TAB),
    ('\r', KEY_RETURN),
    (' ', KEY_SPACE),
    ('\u{f700}', KEY_UP),
    ('\u{f701}', KEY_DOWN),
    ('\u{f702}', KEY_LEFT),
    ('\u{f703}', KEY_RIGHT),
    ('\u{f728}', KEY_DELETE),
    ('\u{f729}', KEY_HOME),
    ('\u{f72b}', KEY_END),
];

/// The letter, the key and what is held with it. `None` if it can't be said.
pub(super) fn of(press: &Press) -> Option<(u16, i16, i16)> {
    let mut letters = press.text.chars();
    let (Some(letter), None) = (letters.next(), letters.next()) else {
        return None;
    };
    let named = NAMED.iter().find(|(other, _)| *other == letter);
    let code = named.map_or(0, |&(_, code)| i16::try_from(code).unwrap_or(0));
    let letter = if (' '..'\u{f700}').contains(&letter) {
        u16::try_from(u32::from(letter)).ok()?
    } else {
        0
    };
    if letter == 0 && code == 0 {
        return None;
    }
    let held = [(press.shift, kShiftKey), (press.command, kCommandKey)];
    let held = held.into_iter().filter(|(on, _)| *on);
    let held = held.fold(0, |held, (_, key)| held | key);
    Some((letter, code, i16::try_from(held).unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_numbers_of_the_format() {
        let press = |text: &str, shift, command| {
            of(&Press {
                text: text.into(),
                command,
                shift,
            })
        };
        // From keycodes.h: space is the 7th, left the 11th, and shift is bit 0.
        assert_eq!(press(" ", false, false), Some((32, 7, 0)));
        assert_eq!(press("a", true, false), Some((97, 0, 1)));
        assert_eq!(press("\u{f702}", false, false), Some((0, 11, 0)));
        assert_eq!(press("z", false, true), Some((122, 0, 4)));
        assert_eq!(press("ab", false, false), None);
        assert_eq!(press("🎹", false, false), None);
    }
}
