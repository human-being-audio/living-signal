//! A file that failed inspection cannot tell us which devices it contains.
//! Keep the saved device and the scan's file names separate.
use super::{
    Family, Window, close,
    panel::{rescan, word},
};
use crate::{theme::Theme, transport::button, window::Stage};
use project::{Format, Id};
use rune::{El, Key, Mods, Tx, col, el, row, text};
use studio::{Condition, GivenUp};

const FILES: &str = "scan-files";
const SCAN: &str = "scan-details-";
const RETRY: &str = "scan-retry";
const BACK: &str = "scan-back";

pub(super) struct Report {
    pub(super) was_open: bool,
    track: usize,
    at: usize,
    pub(super) device: Id,
    label: String,
    format: Format,
    instrument: bool,
    id: String,
}

pub(crate) fn details(w: &Window, track: usize, at: usize, label: &str, t: &Theme) -> Option<El> {
    let device = w.studio.project().strip(track)?.devices.get(at)?;
    let (format, _) = device.identity()?;
    let scan = format!("{} scan", format.name());
    let instance = device.id;
    let name = label.to_owned();
    let show = button(
        &format!("{SCAN}{instance}"),
        &format!("Scan details for {label}"),
        t,
    )
    .press_on_return()
    .description(&scan)
    .help("Check the plugin scan")
    .h(21.)
    .px(5.)
    .child(word(&scan, t.text, t))
    .on_press(move |w: &mut Window, tx: &mut Tx| {
        show_report(w, track, at, instance, &name, tx);
    });
    Some(
        row()
            .key("missing-plugin")
            .items_center()
            .gap(5.)
            .child(crate::transport::word("Missing", t))
            .child(show),
    )
}

fn position(w: &Window, id: Id) -> Option<(usize, usize)> {
    let track = w.chain?;
    let strip = w.studio.project().strip(track)?;
    let at = strip
        .devices
        .iter()
        .position(|d| d.id == id && d.layer == w.layer)?;
    Some((track, at))
}

fn return_to_card(w: &Window, id: Id, tx: &mut Tx) {
    if let Some((track, at)) = position(w, id)
        && let Some(card) = w.device_key(track, at)
    {
        tx.focus(card.clone(), true);
        tx.scroll_into_view_in("chain", card);
    } else {
        tx.focus(super::TOGGLE, true);
    }
}

/// A scan can remove a button. An edit can retire the report or its
/// device. Don't give Return to a neighbouring command in either case.
pub(super) fn keep_focus(w: &mut Window, tx: &mut Tx) {
    let retired = w.library.retired.take();
    let Some(key) = tx.focused() else { return };
    if matches!(key, BACK | FILES | RETRY) {
        if let Some(device) = retired {
            return_to_card(w, device, tx);
        }
    } else if let Some(raw) = key.strip_prefix(SCAN)
        && let Ok(number) = u64::from_str_radix(raw, 16)
    {
        let id = Id::numbered(number);
        let missing = position(w, id)
            .is_some_and(|(track, at)| w.studio.condition(track, at) == Some(Condition::Missing));
        if !missing {
            return_to_card(w, id, tx);
        }
    }
}

fn show_report(w: &mut Window, track: usize, at: usize, device: Id, label: &str, tx: &mut Tx) {
    if w.stage != Stage::Play
        || w.chain != Some(track)
        || w.studio.condition(track, at) != Some(Condition::Missing)
    {
        return;
    }
    let Some(current) = w
        .studio
        .project()
        .strip(track)
        .and_then(|strip| strip.devices.get(at))
        .filter(|d| d.id == device && d.layer == w.layer)
    else {
        return;
    };
    let Some((format, id)) = current.identity() else {
        return;
    };
    let report = Report {
        was_open: w
            .library
            .report
            .as_ref()
            .map_or(w.library.open, |r| r.was_open),
        track,
        at,
        device,
        label: label.to_owned(),
        format,
        instrument: w.visible_instrument(track) == Some(at),
        id: id.to_owned(),
    };
    if !w.library.open {
        w.show_library();
    }
    let b = &mut w.library;
    b.version = b.version.wrapping_add(1);
    b.restore = None;
    b.report = Some(report);
    tx.focus(BACK, true);
    tx.scroll_to_instant(FILES, 0., 0.);
}

pub(super) fn back(w: &mut Window, tx: &mut Tx) -> bool {
    let Some(report) = w.library.report.take() else {
        return false;
    };
    w.library.open = report.was_open;
    return_to_card(w, report.device, tx);
    true
}

fn notice(label: &str, t: &Theme) -> El {
    col()
        .w_full()
        .role("status")
        .label(label)
        .child(text(label).font(t.label()).color(t.quiet).w_full().wrap())
}

fn files(mut list: El, heading: &str, failures: &[GivenUp], t: &Theme) -> El {
    if failures.is_empty() {
        return list;
    }
    list = list.child(notice(heading, t));
    for file in failures {
        let label = format!("{}, {}", file.name, file.why);
        list = list.child(
            col()
                .w_full()
                .py(5.)
                .gap(1.)
                .border_sides([0., 0., 1., 0.], t.line)
                .role("group")
                .label(&label)
                .help(&label)
                .child(
                    text(&file.name)
                        .font(t.label())
                        .color(t.text)
                        .w_full()
                        .wrap(),
                )
                .child(
                    text(&file.why)
                        .font(t.label())
                        .color(t.quiet)
                        .w_full()
                        .wrap(),
                ),
        );
    }
    list
}

impl Report {
    fn results(&self, w: &Window, t: &Theme) -> El {
        let mut list = col()
            .key(FILES)
            .label("Plugin scan results")
            .focusable(true)
            // Scope paging to the report even if the whole list fits.
            .on_key(|_: &mut Window, key, tx| {
                if key.mods != Mods::NONE {
                    return false;
                }
                match key.key {
                    Key::Up => tx.scroll_by_f64(FILES, None, Some(-40.)),
                    Key::Down => tx.scroll_by_f64(FILES, None, Some(40.)),
                    Key::PageUp => tx.scroll_page(FILES, -1),
                    Key::PageDown => tx.scroll_page(FILES, 1),
                    Key::Home => tx.scroll_to_y(FILES, 0.),
                    Key::End => tx.scroll_to_bottom_instant(FILES),
                    _ => return false,
                }
                true
            })
            .w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(rune::ScrollSpec::default())
            .padding(10.)
            .gap(8.)
            .fill(t.ground);
        if !w.studio.hosts_plugins() {
            return list.child(notice("No plugin host in this rehearsal", t));
        }
        let found = w.studio.plugins().iter().any(|p| {
            p.format == self.format && p.id == self.id && p.is_instrument == self.instrument
        });
        let status = if w.studio.finding_plugins() {
            "Finding plugins…"
        } else if found {
            "Found in catalog"
        } else {
            "No matching installation"
        };
        list = list.child(
            col()
                .w_full()
                .role("status")
                .label(status)
                .child(text(status).font(t.title()).color(t.text).w_full().wrap()),
        );
        if let Some(Condition::Stopped(why)) = w.studio.condition(self.track, self.at) {
            list = list.child(notice(&format!("Plugin stopped. {why}"), t));
        }
        if !found && !w.studio.finding_plugins() {
            let help = format!(
                "Check that the {} version is installed, then rescan.",
                self.format.name()
            );
            list = list.child(notice(&help, t));
        }
        let (family, other) = match self.format {
            Format::Vst3 => (Family::Vst3, Family::Clap),
            Format::Clap => (Family::Clap, Family::Vst3),
        };
        let (same, unknown): (Vec<_>, Vec<_>) = w
            .studio
            .given_up()
            .into_iter()
            .filter(|f| !other.includes_file(&f.name))
            .partition(|f| family.includes_file(&f.name));
        if !same.is_empty() || !unknown.is_empty() {
            list = list.child(notice(
                "A failed scan cannot identify the plugins inside a file.",
                t,
            ));
        }
        let heading = format!("{} files that failed", self.format.name());
        list = files(list, &heading, &same, t);
        files(list, "Other scan failures", &unknown, t)
    }

    pub(super) fn view(&self, w: &Window, width: f32, t: &Theme) -> El {
        let title = format!("{} scan details", self.format.name());
        let back = button(BACK, &format!("Back to {}", self.label), t)
            .press_on_return()
            .help("Return to the device · Esc")
            .child(word("Back", t.text, t))
            .on_press(close);
        let signal = w.paint(Some(self.track), t).signal;
        let track = w
            .labels
            .tracks
            .get(self.track)
            .map_or("Mix", String::as_str);
        let role = if self.instrument {
            "Instrument"
        } else {
            "Audio effect"
        };
        let context = format!("{track} · {role}");
        let header = row().w_full().items_center().gap(8.).child(back).child(
            text(&self.label)
                .font(t.title())
                .color(t.text)
                .truncate()
                .shrink(),
        );
        let foot = row()
            .w_full()
            .h(38.)
            .px(10.)
            .items_center()
            .child(word(&title, t.quiet, t))
            .child(el().grow(1.))
            .children(rescan(w, t, RETRY).map(|b| b.fill(t.control)));
        col()
            .key("scan-report")
            .w(width)
            .h_full()
            .fill(t.panel)
            .border_sides([0., 1., 0., 0.], t.line)
            .role("region")
            .label(title)
            .child(el().w_full().h(2.).fill(signal))
            .child(header.h(38.).px(10.))
            .child(
                row()
                    .w_full()
                    .h(23.)
                    .px(10.)
                    .gap(5.)
                    .items_center()
                    .child(word(&context, t.quiet, t)),
            )
            .child(self.results(w, t))
            .child(foot)
    }
}
