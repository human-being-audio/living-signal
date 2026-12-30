//! The library keeps the chain and the song available while browsing.
use super::{
    Family, Library, Role, SEARCH, TOGGLE, changed, close, key, place, row_key, select, toggle,
};
use crate::{
    Window,
    dragging::{self, Destination, Source},
    shape,
    theme::{self, Theme},
    transport::button,
    window::{Menu, Stage},
};
use rune::{Color, El, Key, LineCap, Shape, Tx, canvas, col, el, row, text, text_input};

pub(super) fn glyph(path: &str, ink: Color) -> El {
    canvas(Shape::new().stroke_svg(path, 1.25, LineCap::Round, ink))
        .size(16., 16.)
        .a11y_hidden()
}

pub(super) fn word(s: &str, c: Color, t: &Theme) -> El {
    text(s).font(t.label()).color(c).truncate().shrink()
}

pub(crate) fn opener(w: &Window, named: bool, t: &Theme) -> El {
    let open = w.library.open;
    button(TOGGLE, "Device browser", t)
        .help("Device browser · Option-Command-B / Ctrl-Alt-B")
        .description("Instruments, audio effects and plugins")
        .expanded(open)
        .disabled(w.stage != Stage::Play)
        .fill(if open { t.text } else { t.control })
        .press_on_return()
        .h(26.)
        .gap(5.)
        .px(5.)
        .child(glyph(
            "M2 2H14V14H2Z M6 2V14 M9 6H12 M9 9H12",
            if open { t.well } else { t.text },
        ))
        .children(named.then(|| word("Devices", if open { t.well } else { t.text }, t)))
        .on_press(toggle)
}

fn search(w: &Window, t: &Theme) -> El {
    let input = text_input(&w.library.edit, theme::label())
        .key(SEARCH)
        .label("Search devices")
        .single_line()
        .max_len(120)
        .placeholder("Name, maker or format", t.quiet)
        .grow(1.)
        .min_w(0.)
        .h(26.)
        .py(5.)
        .px(3.)
        .color(t.text)
        .fill(t.well)
        .focus_ring(1., 1., t.text)
        .on_edit(|w: &mut Window| &mut w.library.edit)
        .on_input_change(changed)
        .on_submit(|w: &mut Window, tx: &mut Tx| {
            if let Some(at) = w.library.at
                && !w.library.pause_return
                && !tx.key_repeat()
            {
                place::activate(w, at, tx);
            }
        })
        .on_input_key(|w: &mut Window, event, tx| match event.key {
            Key::Down => {
                if let Some(i) = w.library.first() {
                    select(w, i, tx);
                }
                true
            }
            Key::Escape => {
                close(w, tx);
                true
            }
            _ => false,
        });
    let clear = (!w.library.edit.text.is_empty()).then(|| {
        button("library-clear", "Clear device search", t)
            .w(21.)
            .px(0.)
            .fill(t.well)
            .child(shape::close(t.quiet))
            .on_press(|w: &mut Window, tx: &mut Tx| {
                w.library.edit = rune::TextEdit::default();
                changed(w, tx);
                tx.focus(SEARCH, true);
            })
    });
    row()
        .w_full()
        .h(32.)
        .px(7.)
        .gap(5.)
        .items_center()
        .radius(t.edge(6.))
        .fill(t.well)
        .child(glyph(
            "M11 7A4.5 4.5 0 1 1 2 7A4.5 4.5 0 1 1 11 7M10 10L14 14",
            t.quiet,
        ))
        .child(input)
        .children(clear)
}

fn filter(id: &str, label: &str, active: bool, t: &Theme) -> El {
    let face = if label == "Any format" { "Any" } else { label };
    button(id, label, t)
        .grow(1.)
        .px(3.)
        .h(22.)
        .role("button")
        .checked(active)
        .press_on_return()
        .fill(if active { t.on } else { t.ground })
        .radius(t.edge(4.))
        .child(word(face, if active { t.text } else { t.quiet }, t))
}

fn header(w: &Window, t: &Theme) -> El {
    let b = &w.library;
    let title = row()
        .w_full()
        .items_center()
        .h(26.)
        .gap(5.)
        .child(text("Devices").font(t.title()).color(t.text))
        .child(el().grow(1.))
        .child(
            button("library-sounds", "Browse sounds", t)
                .fill(t.panel)
                .child(word("Sounds", t.quiet, t))
                .press_on_return()
                .on_press(crate::finding::open),
        )
        .child(
            button("library-close", "Close device browser", t)
                .w(22.)
                .px(0.)
                .fill(t.panel)
                .child(shape::close(t.quiet))
                .press_on_return()
                .on_press(close),
        );
    let roles = [Role::All, Role::Instruments, Role::Effects].map(|role| {
        filter(
            &format!("role-{}", role.title()),
            role.title(),
            b.role == role,
            t,
        )
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            if role != w.library.role {
                w.library.gap = None;
                w.library.role = role;
            }
            changed(w, tx);
            tx.focus(SEARCH, true);
        })
    });
    let formats = [
        Family::Any,
        Family::Own,
        Family::Plugins,
        Family::Vst3,
        Family::Clap,
    ]
    .map(|family| {
        filter(
            &format!("format-{}", family.title()),
            family.title(),
            b.family == family,
            t,
        )
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            w.library.family = family;
            changed(w, tx);
            tx.focus(SEARCH, true);
        })
    });
    let group = || {
        row()
            .w_full()
            .padding(2.)
            .gap(2.)
            .radius(t.edge(5.))
            .fill(t.ground)
    };
    col()
        .w_full()
        .padding(8.)
        .gap(5.)
        .child(title)
        .child(search(w, t))
        .child(group().children(roles))
        .child(group().children(formats))
}

fn maker(section: &super::Section, n: usize, folded: bool, t: &Theme) -> El {
    let arrow = if folded {
        shape::folded(t.quiet)
    } else {
        shape::unfolded(t.quiet)
    };
    let id = section.maker.clone();
    button(&id.key(), &section.label, t)
        .w_full()
        .h(26.)
        .px(7.)
        .gap(7.)
        .fill(t.panel)
        .expanded(!folded)
        .press_on_return()
        .child(arrow)
        .child(
            text(section.title.as_str())
                .font(t.title())
                .color(t.text)
                .truncate()
                .shrink(),
        )
        .child(el().grow(1.))
        .child(text(n.to_string()).font(t.index()).color(t.quiet))
        .on_press(move |w: &mut Window| {
            let b = &mut w.library;
            if !b.folded.remove(&id) {
                b.folded.insert(id.clone());
            }
            b.filter(true);
        })
}

fn entry(b: &Library, at: usize, t: &Theme) -> El {
    let r = &b.rows[at];
    let item = &r.item;
    let id = key(b, at);
    let selected = b.at == Some(at);
    let version = b.version;
    let path = if item.instrument() {
        "M1.5 3H14.5V13H1.5Z M5 3V9 M8 3V9 M11 3V9"
    } else {
        "M1 8H3L5 3L8 13L11 5L13 8H15"
    };
    let face = button(&id, &r.label, t)
        .role("option")
        .checked(selected)
        .h(29.)
        .gap(6.)
        .px(7.)
        .w_full()
        .fill(if selected { t.on } else { t.ground })
        .help(r.label.as_str())
        .description("Return or double-click to load. Drag to a track or between devices.")
        .child(glyph(path, if selected { t.text } else { t.quiet }))
        .child(word(item.name(), t.text, t))
        .children(
            r.number
                .map(|i| text(i.to_string()).font(t.index()).color(t.quiet)),
        )
        .child(el().grow(1.))
        .children(
            (item.family() != Family::Own)
                .then(|| text(item.family().title()).font(t.index()).color(t.quiet)),
        )
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            if version == w.library.version {
                select(w, at, tx);
            }
        })
        .on_double_press(move |w: &mut Window, tx: &mut Tx| {
            if version == w.library.version {
                place::activate(w, at, tx);
            }
        })
        .on_key(move |w: &mut Window, k, tx| version == w.library.version && row_key(w, at, k, tx))
        // Tab gets here without a press. What has the focus is what the
        // footer names, and what an edit gives the focus back to.
        .on_focus_change(move |w: &mut Window, focused, _| {
            if focused && version == w.library.version && w.library.visible(at) {
                w.library.at = Some(at);
                w.library.pause_return = false;
            }
        });
    dragging::source(face, Source::Browser { version, at })
}

fn message(words: &str, t: &Theme) -> El {
    row()
        .w_full()
        .h(26.)
        .px(7.)
        .items_center()
        .role("status")
        .label(words)
        .child(word(words, t.quiet, t))
}

fn results(w: &Window, t: &Theme) -> El {
    let b = &w.library;
    let mut list = col()
        .key("library-results")
        .role("listbox")
        .label("Device results")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(rune::ScrollSpec::default())
        .gap(1.)
        .padding(5.)
        .fill(t.ground);
    let plugins = b.family != Family::Own;
    if plugins && crate::devices::DeviceQuery::of(&b.edit.text).unsupported() {
        list = list.child(message("Supported formats · VST3 and CLAP", t));
    }
    for (at, r) in b.rows.iter().enumerate() {
        if let Some(n) = r.group {
            list = list.child(maker(&b.sections[r.section], n, !b.visible(at), t));
        }
        if b.visible(at) {
            list = list.child(entry(b, at, t));
        }
    }
    if b.more != 0 {
        list = list.child(message(&format!("{} more · Refine search", b.more), t));
    }
    if w.studio.finding_plugins() {
        list = list.child(message("Finding plugins…", t));
    }
    if plugins
        && !w.studio.hosts_plugins()
        && (b.found == 0 || matches!(b.family, Family::Plugins | Family::Clap | Family::Vst3))
    {
        return list.child(message("No plugin host in this rehearsal", t));
    }
    let search = crate::devices::Search::of(&b.edit.text);
    let mut failed = 0;
    for f in w
        .studio
        .given_up()
        .into_iter()
        .filter(|f| b.family.includes_file(&f.name) && search.fits(&[&f.name, &f.why]))
    {
        if failed == 0 {
            list = list.child(message("Could not load", t));
        }
        failed += 1;
        let label = format!("{}, {}", f.name, f.why);
        list = list.child(message(&label, t).help(&label));
    }
    if failed == 0 && b.found == 0 && !w.studio.finding_plugins() {
        list = list.child(message("No matching devices", t));
    }
    list
}

pub(super) fn rescan(w: &Window, t: &Theme, key: &str) -> Option<El> {
    w.studio.hosts_plugins().then(|| {
        let scanning = w.studio.finding_plugins();
        let words = if scanning {
            "Finding plugins…"
        } else {
            "Rescan plugins"
        };
        let control = button(key, "Rescan plugins", t)
            .w(118.)
            .h(22.)
            .px(5.)
            .fill(t.panel)
            .child(word(words, t.quiet, t));
        if scanning {
            control.aria_disabled(true).a11y_value("Finding plugins")
        } else {
            control
                .press_on_return()
                .on_press(|w: &mut Window| w.act(studio::Command::FindPlugins))
        }
    })
}

fn footer(w: &Window, t: &Theme) -> El {
    let b = &w.library;
    let count = format!(
        "{} {}",
        b.found,
        if b.found == 1 { "device" } else { "devices" }
    );
    let rescan = rescan(w, t, "library-rescan");
    let info = row()
        .key("library-count")
        .w_full()
        .h(24.)
        .items_center()
        .child(word(&count, t.quiet, t))
        .child(el().grow(1.))
        .children(rescan);
    let foot = col().w_full().gap(3.);
    let Some(at) = b.at else {
        return foot.child(info);
    };
    let item = &b.rows[at].item;
    let version = b.version;
    let (first, other) = place::actions(w, item);
    let primary = first.map_or_else(|| "Choose a position".into(), |p| p.label(w));
    let action_name = |dest: Option<place::Place>, name: &str| {
        if matches!(dest, Some(place::Place::New)) {
            format!("New track with {}", item.name())
        } else {
            name.to_owned()
        }
    };
    let other = other.map(|dest| {
        let name = dest.label(w);
        let label = action_name(Some(dest), &name);
        button(&b.pick().action(w, dest), &label, t)
            .help(label.as_str())
            .px(6.)
            .shrink()
            .child(word(&name, t.text, t))
            .press_on_return()
            .on_press(move |w: &mut Window, tx: &mut Tx| {
                if w.library.version == version && w.library.at == Some(at) {
                    place::secondary(w, tx);
                }
            })
    });
    let label = action_name(first, &primary);
    let id = first.map_or_else(|| "library-choose".into(), |p| b.pick().action(w, p));
    let use_it = button(&id, &label, t)
        .help(label.as_str())
        .px(7.)
        .grow(1.)
        .shrink()
        .h(27.)
        .disabled(first.is_none())
        .press_on_return()
        .gap(5.)
        .fill(t.text)
        .child(shape::add(t.well))
        .child(word(&primary, t.well, t))
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            if w.library.version == version && w.library.at == Some(at) {
                place::activate(w, at, tx);
            }
        });
    let actions = row()
        .w_full()
        .gap(6.)
        .items_center()
        .child(use_it)
        .children(other);
    // The bottom edge remains under the pointer even when the first
    // result adds actions or the last result disappears.
    foot.child(actions).child(info)
}

pub(crate) fn width(w: &Window, whole: f32) -> f32 {
    if w.library.open && w.stage == Stage::Play {
        (whole * 0.238).clamp(266., 354.)
    } else {
        0.
    }
}

pub(crate) fn dock(w: &Window, width: f32, t: &Theme) -> El {
    let dock = col().key(super::DOCK).w(width).h_full();
    if let Some(report) = &w.library.report {
        return dock.child(report.view(w, width, t));
    }
    let foot = footer(w, t);
    dock.child(
        col()
            .key("device-collection")
            .w(width)
            .h_full()
            .fill(t.panel)
            .border_sides([0., 1., 0., 0.], t.line)
            .role("region")
            .label("Device collection")
            .child(header(w, t))
            .child(results(w, t))
            .child(col().w_full().px(9.).py(6.).child(foot)),
    )
}

/// The compact chooser and the full browser share the player's query.
pub(crate) fn browse(menu: Menu, t: &Theme) -> El {
    let label = "Browse instruments and effects";
    button("browse-devices", label, t)
        .fill(t.well)
        .press_on_return()
        .w_full()
        .px(7.)
        .gap(6.)
        .child(glyph("M2 2H14V14H2Z M6 2V14 M9 6H12 M9 9H12", t.text))
        .child(word(label, t.text, t))
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            let Some(track) = w.chain else { return };
            if w.stage != Stage::Play || w.menu != Some(menu) {
                return;
            }
            let (role, target) = match menu {
                Menu::Add => (Role::Effects, Destination::Chain(track)),
                Menu::Instrument => {
                    let target = w.visible_instrument(track).map_or(
                        Destination::Instrument(track),
                        |index| Destination::Device {
                            track,
                            index,
                            after: false,
                        },
                    );
                    (Role::Instruments, target)
                }
                _ => return,
            };
            w.menu = None;
            w.library.edit = std::mem::take(&mut w.search);
            w.library.family = Family::Any;
            w.library.role = role;
            w.library.folded.clear();
            w.show_library();
            w.library.gap = Some(target);
            tx.focus(SEARCH, true);
        })
}
