//! Sound files that are dropped on the window, and where they land.

use std::path::PathBuf;

use project::{Edit, Onto};
use rune::{El, FileDialogOptions, Tx, el};
use studio::{Command, exact_point};

use crate::{
    arrangement::ROW,
    notes::beats,
    theme::Theme,
    window::{Window, chosen},
};

/// Files that come over this land there. Until they do, it shows where that is.
fn takes(over: El, onto: impl Fn(&Window, &Tx) -> Onto + Copy + 'static) -> El {
    over.on_drop_hover(move |window: &mut Window, is_over, tx| {
        window.landing = is_over.then(|| onto(window, tx));
    })
    .on_drop_move(move |window: &mut Window, _, tx| window.landing = Some(onto(window, tx)))
    .on_drop_files(move |window: &mut Window, files, tx| {
        let onto = onto(window, tx);
        window.landing = None;
        window.add_sounds(files, onto);
    })
}

/// The part of the Arrangement that a track has.
pub(crate) fn on_lane(lane: El, window: &Window, track: usize, theme: &Theme) -> El {
    let lane = takes(lane, move |window, tx| {
        let x = tx.drop_point().map_or(0.0, |point| point.x);
        let at = x.max(0.0) / window.arranged.beat();
        let at = window
            .pointer_snap(false)
            .before(window.studio.meters(), at);
        Onto::At { track, at }
    });
    let Some(Onto::At { track: on, at }) = window.landing else {
        return lane;
    };
    if on != track {
        return lane;
    }
    let place = exact_point(at, window.studio.meters());
    let mark = el()
        .key("landing")
        .role("img")
        .label(format!("Lands at {place}"))
        .absolute(beats(at) * window.arranged.beat(), 0.0)
        .size(2.0, ROW - 1.0)
        .fill(theme.text);
    lane.child(mark)
}

const KEPT_SLOT: &str = "A slot keeps an unavailable action. Drop these sounds elsewhere.";

/// Keep the action and explain why a file dropped here cannot land.
pub(crate) fn unavailable(slot: El) -> El {
    slot.accepts_files(|_| false)
        .on_drop_rejected(|window: &mut Window, _, _| {
            window.landing = None;
            window.studio.report(KEPT_SLOT.to_owned());
        })
}

/// A slot in the Launcher.
pub(crate) fn on_slot(
    slot: El,
    window: &Window,
    (track, row): (usize, usize),
    theme: &Theme,
) -> El {
    let here = Onto::Slot { track, row };
    let slot = takes(slot, move |_, _| here);
    if window.landing == Some(here) {
        slot.border(1.0, theme.text)
    } else {
        slot
    }
}

/// The clip that is open.
pub(crate) fn on_clip(editor: El, clip: usize) -> El {
    takes(editor, move |_, _| Onto::Clip(clip))
}

/// Ask for a sound file, for a clip.
pub(crate) fn choose(tx: &mut Tx, clip: usize) {
    let options = FileDialogOptions {
        title: "Sound".into(),
        filters: vec![("Sound".into(), vec!["wav".into()])],
        ..FileDialogOptions::default()
    };
    tx.open_file(options, move |window: &mut Window, answer, _| {
        chosen(window, answer, |path| Command::AddSound {
            path,
            onto: Onto::Clip(clip),
        });
    });
}

impl Window {
    /// Several files go one below the other: into the next slots, or onto the next tracks.
    fn add_sounds(&mut self, files: &[PathBuf], onto: Onto) {
        let project = self.studio.project();
        let (tracks, rows) = (project.tracks.len(), project.scenes.len());
        let room = match onto {
            Onto::Slot { track, row } => {
                // Check the whole drop before growing the song or queuing the first read.
                if (row..row + files.len()).any(|r| project.kept_slot(track, r)) {
                    self.studio.report(KEPT_SLOT.to_owned());
                    return;
                }
                for _ in rows..row + files.len() {
                    self.act(Command::Edit(Edit::AddScene));
                }
                files.len()
            }
            Onto::At { track, .. } => tracks.saturating_sub(track),
            Onto::New { .. } | Onto::Clip(_) => 1,
        };
        for (path, down) in files.iter().take(room).zip(0..) {
            let onto = match onto {
                Onto::Slot { track, row } => Onto::Slot {
                    track,
                    row: row + down,
                },
                Onto::At { track, at } => Onto::At {
                    track: track + down,
                    at,
                },
                Onto::New { .. } | Onto::Clip(_) => onto,
            };
            let path = path.clone();
            self.act(Command::AddSound { path, onto });
        }
        let left = files.len().saturating_sub(room);
        if left > 0 {
            let files = if left == 1 { "file" } else { "files" };
            self.studio
                .report(format!("No room for {left} more {files} there"));
        }
    }
}
