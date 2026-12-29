//! Which clips share a roll and which one receives a newly drawn note.
//! A placement supplies a track and a starting point, never a second copy
//! of the notes of a clip.

use std::collections::HashMap;

use project::{Id, Named, Placement, Project};
use rune::{
    Align, El, HasPopup, Key, LineCap, ScrollSpec, Shape, Side, Tx, canvas, col, row, text,
};
use studio::exact_point;
use timing::Quarters;

use super::Open;
use crate::{
    Window, grid, shape,
    theme::{self, Theme},
    transport::{button, list},
};

#[derive(Clone, Copy)]
struct Site {
    placement: Id,
    track: usize,
    id: Id,
    at: Quarters,
    order: usize,
}

struct Source {
    id: Id,
    clip: usize,
    first: Option<Site>,
    count: usize,
}

impl Source {
    fn link(&mut self, site: Site) {
        if self.first.is_none_or(|first| site.order < first.order) {
            self.first = Some(site);
        }
        self.count += 1;
    }

    fn track(&self, project: &Project) -> Option<usize> {
        let first = self.first?;
        (project.tracks.get(first.track)?.id == first.id).then_some(first.track)
    }

    fn description(&self, window: &Window) -> String {
        let Some(site) = self.first else {
            return "No linked placement in Arrangement".into();
        };
        let at = exact_point(site.at, window.studio.meters());
        if self.count == 1 {
            format!("1 placement at {at} in Arrangement")
        } else {
            format!("{} placements, first at {at} in Arrangement", self.count)
        }
    }
}

#[derive(Default)]
pub(crate) struct Sources {
    entries: Vec<Source>,
    by_id: HashMap<Id, usize>,
    /// Which clip each selected placement played, and its order in the selection.
    links: HashMap<Id, (Id, usize)>,
    choosing: bool,
}

impl Sources {
    pub(crate) fn from_selection(project: &Project, selected: &[(usize, Placement)]) -> Self {
        let mut all = Self::default();
        for (order, &(track, piece)) in selected.iter().enumerate() {
            let clip = piece.clip as usize;
            let (Some(on), Some(source)) = (project.tracks.get(track), project.clips.get(clip))
            else {
                continue;
            };
            if all.links.contains_key(&piece.id) {
                continue;
            }
            let id = source.id;
            let index = all.entry(id, clip);
            all.links.insert(piece.id, (id, order));
            all.entries[index].link(Site {
                track,
                id: on.id,
                placement: piece.id,
                at: piece.at,
                order,
            });
        }
        all
    }

    fn entry(&mut self, id: Id, clip: usize) -> usize {
        *self.by_id.entry(id).or_insert_with(|| {
            let index = self.entries.len();
            self.entries.push(Source {
                id,
                clip,
                first: None,
                count: 0,
            });
            index
        })
    }

    pub(crate) fn ids(&self) -> impl ExactSizeIterator<Item = Id> + '_ {
        self.entries.iter().map(|entry| entry.id)
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    fn get(&self, id: Id) -> Option<&Source> {
        self.entries.get(*self.by_id.get(&id)?)
    }

    pub(crate) fn index(&self, id: Id) -> Option<usize> {
        Some(self.get(id)?.clip)
    }

    pub(crate) fn track(&self, project: &Project, id: Id) -> Option<usize> {
        self.get(id)?.track(project)
    }

    pub(super) fn placement(&self, id: Id) -> Option<Id> {
        Some(self.get(id)?.first?.placement)
    }

    pub(crate) fn hue(&self, project: &Project, id: Id) -> Option<u16> {
        Some(project.hue(self.track(project, id)?))
    }

    pub(crate) fn title(&self, project: &Project, id: Id) -> String {
        let Some(entry) = self.get(id) else {
            return String::new();
        };
        let Some(clip) = project.clips.get(entry.clip).filter(|clip| clip.id == id) else {
            return String::new();
        };
        if let Some(track) = entry.track(project) {
            format!("{} · {}", project.tracks[track].name, clip.name)
        } else {
            clip.name.clone()
        }
    }

    /// Run when the project changes. Remember even a missing placement.
    /// Undo can bring it back, and its clip is editable in the meantime.
    pub(crate) fn tidy(&mut self, project: &Project, active: Option<Id>) -> Option<usize> {
        if self.links.is_empty() {
            return None;
        }
        // Most edits leave every clip in place. Only scan the clip list
        // when one of the remembered indices is wrong.
        let matches = |source: &Source| {
            project
                .clips
                .get(source.clip)
                .is_some_and(|clip| clip.id == source.id)
        };
        if !self.entries.iter().all(matches) {
            for (clip, part) in project.clips.iter().enumerate() {
                if let Some(&index) = self.by_id.get(&part.id) {
                    self.entries[index].clip = clip;
                }
            }
            self.entries.retain(matches);
            self.by_id.clear();
            for (index, source) in self.entries.iter().enumerate() {
                self.by_id.insert(source.id, index);
            }
        }
        for source in &mut self.entries {
            source.first = None;
            source.count = 0;
        }
        for (track, on) in project.tracks.iter().enumerate() {
            for piece in &on.placements {
                let Some(&(id, order)) = self.links.get(&piece.id) else {
                    continue;
                };
                let Some(source) = self
                    .by_id
                    .get(&id)
                    .and_then(|&i| self.entries.get_mut(i))
                    .filter(|s| s.clip == piece.clip as usize)
                else {
                    return self.relink(project, active);
                };
                source.link(Site {
                    track,
                    id: on.id,
                    placement: piece.id,
                    at: piece.at,
                    order,
                });
            }
        }
        if self.len() < 2 {
            self.close();
        }
        None
    }

    /// A crop or an independent copy keeps the placement but changes its
    /// source. Split or merge the layers in the original selection order.
    /// The first selected link to the active source stays active.
    fn relink(&mut self, project: &Project, active: Option<Id>) -> Option<usize> {
        let mut present = HashMap::with_capacity(self.links.len());
        for (track, on) in project.tracks.iter().enumerate() {
            for piece in &on.placements {
                if let Some(&(_, order)) = self.links.get(&piece.id) {
                    let site = Site {
                        track,
                        id: on.id,
                        placement: piece.id,
                        at: piece.at,
                        order,
                    };
                    present.insert(piece.id, (piece.clip as usize, site));
                }
            }
        }

        let mut links: Vec<_> = self
            .links
            .iter()
            .map(|(&p, &(id, order))| (order, p, id))
            .collect();
        links.sort_unstable_by_key(|&(order, ..)| order);
        let mut next = Self::default();
        let mut focus = None;
        for (order, piece, old) in links {
            let place = present.get(&piece);
            // A deleted placement may return on undo. Keep its old clip
            // editable while that source still belongs to the song.
            let Some(clip) = place.map(|&(clip, _)| clip).or_else(|| self.index(old)) else {
                next.links.insert(piece, (old, order));
                continue;
            };
            let Some(source) = project.clips.get(clip) else {
                continue;
            };
            let index = next.entry(source.id, clip);
            next.links.insert(piece, (source.id, order));
            if let Some(&(_, site)) = place {
                next.entries[index].link(site);
            }
            if Some(old) == active && focus.is_none() {
                focus = Some(clip);
            }
        }
        *self = next;
        focus
    }

    pub(crate) fn close(&mut self) {
        self.choosing = false;
    }
}

const CHOOSER: &str = "active-clip";

impl Window {
    /// Open the list of clips that share the piano roll.
    pub fn show_sources(&mut self) {
        if let Some(open) = &mut self.open {
            open.sources.choosing = open.sources.len() > 1;
        }
    }
}

fn item(id: Id) -> String {
    format!("source-{id}")
}

fn focus(id: Id, tx: &mut Tx) {
    tx.focus(item(id), true);
    tx.scroll_into_view(item(id));
}

fn close(window: &mut Window, tx: &mut Tx) {
    if let Some(open) = &mut window.open {
        open.sources.close();
        tx.focus(CHOOSER, true);
    }
}

fn count(notes: usize) -> String {
    let noun = if notes == 1 { "note" } else { "notes" };
    format!("{notes} {noun} selected")
}

fn rename(window: &Window, open: &Open, theme: &Theme) -> El {
    let name = &window.studio.project().clips[open.clip].name;
    let pencil = "M1.5 10.5 L2 7.5 L8.5 1 L11 3.5 L4.5 10 Z M7 2.5 L9.5 5";
    let shape = Shape::new().stroke_svg(pencil, 1.2, LineCap::Round, theme.text);
    button("clip-name", &format!("Rename {name}"), theme)
        .w(24.0)
        .px(0.0)
        .press_on_return()
        .child(canvas(shape).size(12.0, 12.0).a11y_hidden())
        .on_press(|window: &mut Window, tx: &mut Tx| {
            if let Some(open) = &window.open {
                window.name(Named::Clip(open.clip), tx);
            }
        })
}

pub(crate) fn chooser(window: &Window, open: &Open, compact: bool, theme: &Theme) -> El {
    let project = window.studio.project();
    let id = project.clips[open.clip].id;
    let sources = &open.sources;
    let title = sources.title(project, id);
    let at = sources.by_id.get(&id).copied().unwrap_or_default() + 1;
    let total = sources.len();
    let selected = count(open.selected.len());
    let value = format!("Clip time, {at} of {total}, {title}, {selected}");
    let dot = sources.hue(project, id).map(|hue| grid::swatch(hue, theme));
    let choose = button(CHOOSER, "Active clip", theme)
        .has_popup(HasPopup::Menu)
        .expanded(sources.choosing)
        .a11y_value(value)
        .press_on_return()
        .gap(5.0)
        .w(if compact { 166.0 } else { 246.0 })
        .help(&title)
        .shrink()
        .min_w(142.0)
        .children((!compact).then(|| text("Clip time").font(theme::small()).color(theme.quiet)))
        .children(dot)
        .child(
            text(if compact && open.expanded {
                project.clips[open.clip].name.clone()
            } else {
                title
            })
            .font(theme::label())
            .color(theme.text)
            .truncate()
            .grow(1.0),
        )
        .child(
            text(format!("{at}/{total}"))
                .font(theme::small())
                .color(theme.quiet),
        )
        .child(shape::unfolded(theme.text))
        .on_press(move |window: &mut Window, tx: &mut Tx| {
            window.show_sources();
            focus(id, tx);
        });
    row()
        .gap(3.0)
        .shrink()
        .child(choose)
        .child(rename(window, open, theme))
}

fn navigate(window: &Window, key: &Key, tx: &mut Tx, index: usize) -> bool {
    let Some(open) = &window.open else {
        return false;
    };
    let len = open.sources.len();
    if !open.sources.choosing || index >= len {
        return false;
    }
    let next = match key {
        Key::Down => (index + 1) % len,
        Key::Up => index.checked_sub(1).unwrap_or(len - 1),
        Key::Home => 0,
        Key::End => len - 1,
        Key::Tab | Key::Enter | Key::Escape => return false,
        // No edit in the piano roll while the list has the keys.
        _ => return true,
    };
    focus(open.sources.entries[next].id, tx);
    true
}

pub(crate) fn menu(window: &Window, height: f32, theme: &Theme) -> Option<El> {
    let open = window.open.as_ref()?;
    let sources = &open.sources;
    if !sources.choosing || sources.len() < 2 {
        return None;
    }
    let project = window.studio.project();
    let active = project.clips.get(open.clip)?.id;
    let mut selected = HashMap::new();
    for hit in &open.selected {
        *selected.entry(hit.clip).or_insert(0_usize) += 1;
    }
    let outer = list("source-menu", CHOOSER, (Side::Top, Align::Start), theme)
        .w(358.0)
        .max_h(((height - super::TOP - 8.0) / 2.0).clamp(80.0, 320.0))
        .modal_tx(true, close);
    let mut rows = col()
        .key("sources")
        .role("menu")
        .label("Clip time")
        .w_full()
        .gap(2.0)
        .min_h(0.0)
        .shrink()
        .scroll(ScrollSpec::default());
    for (index, entry) in sources.entries.iter().enumerate() {
        let id = entry.id;
        let on = active == id;
        let name = format!("{} · {}", index + 1, sources.title(project, id));
        let marked = selected.get(&id).copied().unwrap_or_default();
        let dot = sources.hue(project, id).map(|hue| grid::swatch(hue, theme));
        let linked = (entry.count > 1).then(|| format!("{} placements", entry.count));
        let checked = text(if on { "✓" } else { "" })
            .w(13.0)
            .font(theme::label())
            .color(theme.text);
        let quiet = |words| text(words).font(theme::small()).color(theme.quiet);
        let choice = button(&item(id), &name, theme)
            .role("menuitemradio")
            .checked(on)
            .a11y_value(count(marked))
            .description(entry.description(window))
            .press_on_return()
            .fill(if on { theme.on } else { theme.control })
            .w_full()
            .justify_start()
            .gap(5.0)
            .child(checked)
            .children(dot)
            .child(
                text(name)
                    .font(theme::label())
                    .color(theme.text)
                    .truncate()
                    .grow(1.0),
            )
            .children(linked.map(quiet))
            .children((marked > 0).then(|| quiet(format!("{marked} selected"))))
            .on_key(move |window: &mut Window, key, tx| navigate(window, &key.key, tx, index))
            .on_press(move |window: &mut Window, tx: &mut Tx| {
                window.activate_source(id);
                close(window, tx);
            });
        rows = rows.child(choice);
    }
    Some(outer.child(rows))
}

#[cfg(test)]
mod tests {
    use super::Sources;
    use project::Placement;
    use timing::Quarters;

    #[test]
    fn the_first_selected_link_gives_a_clip_its_colour_even_after_an_edit() {
        let mut song = crate::jam();
        song.tracks[0].hue = Some(97);
        song.tracks[1].hue = Some(23);
        let drums = song.tracks[0].placements[0];
        let bass = song.tracks[1].placements[0];
        let link = Placement {
            at: Quarters::whole(512),
            length: Quarters::whole(4),
            ..Placement::default()
        };
        song.tracks[1].placements.push(link);
        let mut sources = Sources::from_selection(&song, &[(1, link), (0, drums), (1, bass)]);
        let two_step = song.clips[0].id;
        let long = song.clips[1].id;
        assert_eq!(sources.tidy(&song, None), None);
        assert_eq!(sources.hue(&song, two_step), Some(23));
        assert_eq!(sources.title(&song, two_step), "Bass · Two step");
        song.tracks[1].placements.pop();
        assert_eq!(sources.tidy(&song, None), None);
        assert_eq!(sources.hue(&song, two_step), Some(97));
        assert_eq!(sources.title(&song, two_step), "Drums · Two step");

        sources.choosing = true;
        song.scenes = project::List::default();
        song.clips.remove(0);
        song.tracks[0].placements.clear();
        song.tracks[1].placements[0].clip = 0;
        assert_eq!(sources.tidy(&song, None), None);
        assert!(!sources.choosing);
        assert_eq!(sources.index(two_step), None);
        assert_eq!(sources.index(long), Some(0));
        assert_eq!(sources.title(&song, long), "Bass · Long");
    }
}
