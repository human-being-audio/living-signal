//! Failed files scroll with the results. Rescan stays under the pointer.

use rune::{El, el, text};
use studio::{Command, GivenUp};

use super::{Menu, Search, Theme, Window, button, line, theme, word};

pub(super) fn finish(
    whole: El,
    rows: El,
    window: &Window,
    menu: Menu,
    height: f32,
    theme: &Theme,
) -> El {
    if !matches!(menu, Menu::Add | Menu::Instrument | Menu::Voice(_)) {
        return whole.child(rows);
    }
    let search = Search::of(&window.search.text);
    let given_up = window.studio.given_up().into_iter();
    let given_up = given_up.filter(|file| search.fits(&[&file.name]));
    let given_up = given_up.map(|GivenUp { name, why }| {
        line()
            .role("group")
            .label(format!("{name}, {why}"))
            .child(word(&name, theme))
            .child(el().grow(1.0))
            .child(word(&why, theme))
    });
    let again = window.studio.hosts_plugins().then(|| rescan(window, theme));
    // Keep the same anchor when a single result becomes a full list.
    let (whole, rows) = if again.is_some() {
        (whole.h((height - 8.).max(0.)), rows.grow(1.))
    } else {
        (whole, rows)
    };
    let browser =
        matches!(menu, Menu::Add | Menu::Instrument).then(|| crate::library::browse(theme));
    whole
        .child(rows.children(given_up))
        .children(again)
        .children(browser)
}

fn rescan(window: &Window, theme: &Theme) -> El {
    let scanning = window.studio.finding_plugins();
    let action = if scanning {
        "Finding plugins…"
    } else {
        "Find plugins again"
    };
    let color = if scanning { theme.quiet } else { theme.text };
    let again = button("find-plugins", action, theme)
        .w_full()
        .justify_start()
        .child(text(action).font(theme::label()).color(color));
    if scanning {
        again.aria_disabled(true)
    } else {
        again
            .press_on_return()
            .on_press(|window: &mut Window| window.act(Command::FindPlugins))
    }
}
