//! Suggest recordings from the same clock. The song checks every
//! interval and the current cuts before accepting a link.

use std::collections::HashMap;

use project::{Comp, Id, Project, TakeEdit};
use rune::{El, Tx, el, row};

use super::{
    Editor, Window, apply,
    panel::{action, words},
};
use crate::theme::Theme;

pub(super) struct List {
    pub(super) linked: String,
    others: Vec<(Id, String)>,
    index: usize,
}

impl List {
    pub(super) fn new(p: &Project, current: &Comp) -> Self {
        let mut names = HashMap::new();
        for track in &p.tracks {
            for placed in &track.placements {
                if let Some(clip) = p.clips.get(placed.clip as usize) {
                    names.entry(clip.id).or_insert(track.name.as_str());
                }
            }
        }
        for clip in &p.clips {
            names.entry(clip.id).or_insert(clip.name.as_str());
        }
        let describe = |c: &Comp| {
            let names: Vec<_> = c
                .members
                .iter()
                .filter_map(|m| names.get(&m.clip).copied())
                .collect();
            names.join(", ")
        };
        let file = p.sound_index();
        let clock = |c: &Comp| {
            let lane = c.members.first()?.lanes.first()?;
            let sound = file(lane.sound)?;
            Some((sound.recorded?, sound.rate, lane.pass, lane.from, lane.at))
        };
        let own = clock(current);
        let mut others = Vec::new();
        for group in &p.comps {
            if group.id != current.id
                && group.length == current.length
                && own.is_some()
                && clock(group) == own
                && let Some(member) = group.members.first()
            {
                others.push((member.clip, describe(group)));
            }
        }
        Self {
            linked: describe(current),
            others,
            index: 0,
        }
    }

    fn next(&mut self) {
        self.index = (self.index + 1)
            .checked_rem(self.others.len())
            .unwrap_or_default();
    }
}

pub(super) fn view(e: &Editor, group: &Comp, theme: &Theme) -> Option<El> {
    let mics = &e.mics;
    let linked = group.members.len() > 1;
    if !linked && mics.others.is_empty() {
        return None;
    }
    let who = if linked {
        format!("Linked · {}", mics.linked)
    } else {
        format!("Microphone · {}", mics.linked)
    };
    let mut line = row()
        .items_center()
        .gap(6.0)
        .w_full()
        .child(words(&who, theme).color(theme.text))
        .child(el().grow(1.0));
    if let Some((id, title)) = mics.others.get(mics.index) {
        let other = *id;
        let called = format!("Link with {title}");
        line = line.child(words(title, theme).max_w(218.0));
        if mics.others.len() > 1 {
            line = line.child(
                action("comp-next-mic", "Next microphone", "Next", theme).on_press(
                    |w: &mut Window| {
                        if let Some(editor) = w.comp.as_mut() {
                            editor.mics.next();
                            editor.message = None;
                        }
                    },
                ),
            );
        }
        line = line.child(
            action("comp-link", &called, "Link", theme)
                .help("Make the same choices together on these microphones")
                .on_press(move |w: &mut Window, tx: &mut Tx| {
                    apply(w, tx, TakeEdit::Link { other });
                }),
        );
    }
    if linked {
        line = line.child(
            action("comp-unlink", "Unlink this microphone", "Unlink", theme)
                .help("Keep this comp and make separate choices from now on")
                .on_press(|w: &mut Window, tx: &mut Tx| apply(w, tx, TakeEdit::Unlink)),
        );
    }
    Some(line)
}
