//! A lane is a choice of recording, never another track in the mix.
//! Only a completed swipe or a single command changes the song.

mod input;
mod microphones;
mod panel;
mod strips;

use project::{Comp, Id, TakeEdit, TakeLanes};
use rune::{LiveRegion, Tx};
use studio::{AuditionPhrase, Command};
use timing::Quarters;

use crate::{Window, selection::Revision, window::Showing};
pub(crate) use input::keys;
pub(crate) use panel::view;

const CHOOSE: &str = "Choose one clip with recorded passes";

#[derive(Clone, Copy)]
struct Source {
    clip: Id,
    origin: Quarters,
    back: &'static str,
}

#[derive(Clone, Copy)]
struct Selection {
    pass: u64,
    start: Quarters,
    end: Quarters,
}

pub(crate) struct Editor {
    source: Source,
    revision: Revision,
    opened: u64,
    selected: Selection,
    before: Option<Selection>,
    message: Option<String>,
    hearing: bool,
    mics: microphones::List,
}

impl Editor {
    fn channel<'a>(&self, window: &'a Window) -> Option<(&'a Comp, &'a TakeLanes)> {
        window.studio.project().take_lanes(self.source.clip)
    }

    fn audition(&self, raw: bool) -> AuditionPhrase {
        AuditionPhrase {
            clip: self.source.clip,
            origin: self.source.origin,
            start: self.selected.start,
            end: self.selected.end,
            pass: raw.then_some(self.selected.pass),
        }
    }

    fn cancel_drag(&mut self) -> bool {
        if let Some(before) = self.before.take() {
            self.selected = before;
            return true;
        }
        false
    }
}

fn from_arrangement(window: &Window) -> Option<Source> {
    let [(_, p)] = window.arranged.selected.as_slice() else {
        return None;
    };
    let clip = window.studio.project().clips.get(p.clip as usize)?.id;
    Some(Source {
        clip,
        origin: p.at.minus(p.offset).ok()?,
        back: "clip-actions",
    })
}

fn from_notes(window: &Window) -> Option<Source> {
    let clip = window
        .studio
        .project()
        .clips
        .get(window.open.as_ref()?.clip)?
        .id;
    Some(Source {
        clip,
        origin: Quarters::ZERO,
        back: "open-lanes",
    })
}

pub(crate) fn available(window: &Window) -> bool {
    from_arrangement(window).is_some_and(|s| window.studio.project().take_lanes(s.clip).is_some())
}

fn begin(window: &mut Window, source: Source) -> Option<()> {
    let p = window.studio.project();
    let (comp, _) = p.take_lanes(source.clip)?;
    let start = Quarters::ZERO
        .minus(source.origin)
        .ok()?
        .max(Quarters::ZERO);
    let (pick, end) = comp.phrase(start)?;
    let selected = Selection {
        pass: pick.pass,
        start,
        end,
    };
    let mics = microphones::List::new(p, comp);
    window.comp = Some(Box::new(Editor {
        source,
        revision: window.revision(),
        opened: window.studio.opened(),
        selected,
        before: None,
        message: None,
        hearing: false,
        mics,
    }));
    nearby(window);
    Some(())
}

fn open(window: &mut Window, target: Option<Source>, tx: &mut Tx) {
    if target.and_then(|s| begin(window, s)).is_some() {
        focus(window, tx);
    } else {
        window.studio.report(CHOOSE.into());
    }
}

pub(crate) fn shortcut(window: &mut Window, tx: &mut Tx) {
    if let Some(s) = from_notes(window)
        && window.studio.project().take_lanes(s.clip).is_some()
    {
        open(window, Some(s), tx);
    } else if window.showing == Showing::Arrangement {
        arrangement(window, tx);
    } else {
        window.studio.report(CHOOSE.into());
    }
}

pub(crate) fn arrangement(window: &mut Window, tx: &mut Tx) {
    open(window, from_arrangement(window), tx);
}

pub(crate) fn source(window: &mut Window, tx: &mut Tx) {
    open(window, from_notes(window), tx);
}

impl Window {
    /// Show the source clip's take lanes, as from the clip editor.
    pub fn show_take_lanes(&mut self, clip: usize) {
        self.show_notes(clip, false);
        if let Some(s) = from_notes(self) {
            begin(self, s);
        }
    }
}

fn nearby(window: &mut Window) {
    let mut files = Vec::new();
    if let Some(editor) = &window.comp
        && let Some((_, member)) = editor.channel(window)
    {
        let lanes = &member.lanes;
        let at = lanes.partition_point(|l| l.pass < editor.selected.pass);
        let first = at.saturating_sub(3).min(lanes.len().saturating_sub(7));
        files.extend(lanes.iter().skip(first).take(7).map(|l| l.sound));
    }
    window.studio.show_passes(&files);
}

fn focus(window: &Window, tx: &mut Tx) {
    if let Some(editor) = window.comp.as_ref() {
        tx.focus(format!("lane-{}", editor.selected.pass), true);
    }
}

fn close(window: &mut Window, tx: &mut Tx) {
    if let Some(editor) = window.comp.take() {
        nearby(window);
        if editor.hearing {
            window.act(Command::StopAudition);
        }
        tx.focus(editor.source.back, true);
    }
}

pub(crate) fn observe(window: &mut Window) {
    let Some(editor) = window.comp.as_ref() else {
        return;
    };
    let revision = window.revision();
    if editor.opened == window.studio.opened() && editor.revision == revision {
        return;
    }
    let Some(mut editor) = window.comp.take() else {
        return;
    };
    if editor.hearing {
        window.studio.act(Command::StopAudition);
        editor.hearing = false;
    }
    if editor.opened != window.studio.opened() {
        nearby(window);
        return;
    }
    editor.cancel_drag();
    editor.message = None;
    if let Some((group, voice)) = editor.channel(window)
        && editor.selected.end <= group.length
        && voice.pass(editor.selected.pass).is_some()
    {
        editor.mics = microphones::List::new(window.studio.project(), group);
        editor.revision = revision;
        window.comp = Some(editor);
    }
    nearby(window);
}

fn stop(window: &mut Window) {
    if let Some(editor) = window.comp.as_mut()
        && std::mem::take(&mut editor.hearing)
    {
        window.act(Command::StopAudition);
    }
}

fn change(window: &mut Window, selected: Selection) {
    stop(window);
    if let Some(editor) = window.comp.as_mut() {
        editor.message = None;
        let moved = editor.selected.pass != selected.pass;
        editor.selected = selected;
        if moved {
            nearby(window);
        }
    }
}

fn hear(window: &mut Window, raw: bool) {
    let Some(editor) = window.comp.as_mut() else {
        return;
    };
    if editor.before.is_some() {
        return;
    }
    let choice = editor.audition(raw);
    if window.studio.auditioning_phrase() == Some(choice) {
        stop(window);
        return;
    }
    editor.hearing = true;
    editor.message = None;
    window.act(Command::HearPhrase(choice));
}

fn describe(window: &Window, tx: &mut Tx, action: &str) {
    if let Some(editor) = window.comp.as_ref() {
        let s = editor.selected;
        let pass = s.pass.saturating_add(1);
        let span = panel::interval(window, s.start, s.end);
        let microphones = &editor.mics.linked;
        tx.announce(
            format!("{action} pass {pass}, {span}. {microphones}"),
            LiveRegion::Polite,
        );
    }
}

fn apply(window: &mut Window, tx: &mut Tx, edit: TakeEdit) {
    stop(window);
    let Some(editor) = window.comp.as_ref() else {
        return;
    };
    if editor.before.is_some() {
        return;
    }
    let revision = editor.revision;
    let s = editor.source;
    let mut message = None;
    match window
        .studio
        .project()
        .comp_edit(s.clip, s.origin, revision.rate, edit)
    {
        Ok(plan) => {
            window.act(Command::Edit(plan));
            if revision == window.revision() {
                message = Some(
                    window
                        .studio
                        .problem()
                        .unwrap_or("Could not change the comp")
                        .to_owned(),
                );
            } else if let TakeEdit::Move { to, .. } = edit
                && let Some(editor) = &mut window.comp
                && let Some((group, _)) = window.studio.project().take_lanes(s.clip)
                && let Some((pick, end)) = group.phrase(to)
            {
                editor.selected = Selection {
                    start: to,
                    end,
                    pass: pick.pass,
                };
                nearby(window);
            }
        }
        Err(why) => message = Some(why.into()),
    }
    if message.is_none() {
        match edit {
            TakeEdit::Pick { .. } => describe(window, tx, "Picked"),
            TakeEdit::Move { .. } => describe(window, tx, "Moved join for"),
            TakeEdit::Link { .. } | TakeEdit::Unlink => describe(window, tx, "Editing"),
            TakeEdit::Slip { frames, .. } => {
                let direction = if frames < 0 { "earlier" } else { "later" };
                tx.announce(format!("Reading one frame {direction}"), LiveRegion::Polite);
            }
            TakeEdit::Fade { frames, .. } => {
                tx.announce(format!("Crossfade, {frames} frames"), LiveRegion::Polite);
            }
        }
    }
    if let Some(editor) = &mut window.comp {
        editor.message = message;
    }
}

fn pick(window: &mut Window, tx: &mut Tx) {
    if let Some(editor) = &window.comp {
        let Selection { pass, start, end } = editor.selected;
        apply(window, tx, TakeEdit::Pick { pass, start, end });
    }
}

fn history(window: &mut Window, forward: bool, tx: &mut Tx) {
    if let Some(editor) = window.comp.as_mut() {
        if editor.cancel_drag() {
            return;
        }
        let back = editor.source.back;
        stop(window);
        window.act(if forward {
            Command::Redo
        } else {
            Command::Undo
        });
        if window.comp.is_some() {
            focus(window, tx);
        } else {
            tx.focus(back, true);
        }
    }
}
