//! Failed files scroll with the results. Rescan stays under the pointer.

use rune::{El, el, text};
use studio::{Command, GivenUp};

use super::{Menu, Search, Theme, Window, button, line, theme, word};

pub(super) fn field(input: El, menu: Menu, t: &Theme) -> El {
    let hint = if menu == Menu::Add {
        "Effect, maker or format"
    } else {
        "Instrument, maker or format"
    };
    input
        .max_len(120)
        .placeholder(hint, t.quiet)
        .radius(t.edge(5.))
        .focus_ring(1., 1., t.text)
}

pub(super) fn hints(mut rows: El, window: &Window, t: &Theme) -> El {
    if window.choices_paused() {
        rows = rows.child(notice("Results changed · Choose a device", t));
    }
    if crate::devices::DeviceQuery::of(&window.search.text).unsupported() {
        rows = rows.child(notice("Supported formats · VST3 and CLAP", t));
    }
    rows
}

fn notice(s: &str, theme: &Theme) -> El {
    line().role("status").label(s).child(word(s, theme))
}

pub(super) fn finish(
    whole: El,
    rows: El,
    window: &Window,
    menu: Menu,
    height: f32,
    theme: &Theme,
    empty: bool,
) -> El {
    if !menu.is_device() {
        return whole.child(rows);
    }
    let search = Search::of(&window.search.text);
    let given_up = window.studio.given_up().into_iter();
    let mut given_up = given_up
        .filter(|file| search.fits(&[&file.name, &file.why]))
        .peekable();
    let mut rows = rows;
    if given_up.peek().is_some() {
        rows = rows.child(notice("Could not load", theme));
    } else if empty && !window.studio.finding_plugins() {
        let reason = if window.studio.hosts_plugins() {
            "No matching devices"
        } else {
            "No plugin host in this rehearsal"
        };
        rows = rows.child(notice(reason, theme));
    }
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
        matches!(menu, Menu::Add | Menu::Instrument).then(|| crate::library::browse(menu, theme));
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
        .border_sides([1., 0., 0., 0.], theme.line)
        .child(text(action).font(theme::label()).color(color));
    if scanning {
        again.aria_disabled(true)
    } else {
        again
            .press_on_return()
            .on_press(|window: &mut Window| window.act(Command::FindPlugins))
    }
}
