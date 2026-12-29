//! Keep targeting a clip separate from firing it.
use super::{
    Cell, Command, Does, Edit, El, ROW, Stage, TRACK, Theme, Tx, Window, row, slot_key, text,
};
use crate::{context::Popup, window::Menu};
use rune::PointerPress;

pub(super) fn live(w: &Window, t: &Theme) -> Option<El> {
    if w.stage != Stage::Play {
        return None;
    }
    let on = w.gestures.live;
    Some(
        crate::transport::button("live", "Live", t)
            .h(ROW)
            .px(5.)
            .checked(on)
            .help("Live · launch from the whole slot")
            .description("Launch clips from the whole slot")
            .fill(if on { t.text } else { t.control })
            .child(
                text("Live")
                    .font(t.label())
                    .color(if on { t.well } else { t.text }),
            )
            .on_press(|w: &mut Window| w.gestures.live = !w.gestures.live),
    )
}

pub(crate) fn select(w: &mut Window, track: usize, scene: usize) {
    w.gestures.slot = w
        .studio
        .clip(track, scene)
        .map(|c| (w.track_id(track), w.scene_id(scene), c.id));
}

pub(super) fn selected(w: &Window, track: usize, scene: usize) -> bool {
    w.gestures.slot.is_some_and(|(t, r, c)| {
        t == w.track_id(track)
            && r == w.scene_id(scene)
            && w.studio.clip(track, scene).is_some_and(|clip| clip.id == c)
    })
}

fn slot_actions(
    w: &mut Window,
    track: usize,
    scene: usize,
    origin: String,
    at: PointerPress,
    tx: &mut Tx,
) {
    if w.stage == Stage::Map {
        return;
    }
    let mut p = Popup::new(
        w.labels
            .slot(track, scene, super::title(&w.studio, track, scene)),
        origin,
    );
    if w.studio.clip(track, scene).is_some() {
        select(w, track, scene);
        p.add("Edit clip", move |w, tx| w.open_slot(track, scene, tx));
        p.add("Launch clip", move |w, _| {
            w.act(
                Does::LaunchSlot {
                    track: super::short(track),
                    row: super::short(scene),
                }
                .into(),
            );
        });
        p.add("Place at Start", move |w, tx| {
            w.place_at_start(scene, Some(track), tx);
        });
    } else if w.studio.project().vacant_slot(track, scene) {
        if let Some(from) = selection(w)
            && let Some(edit) = crate::dragging::move_slot(w, from, (track, scene))
        {
            p.add("Move selected clip here", move |w, tx| {
                crate::dragging::apply(w, edit, tx);
            });
        }
        p.add("New clip", move |w, tx| w.open_slot(track, scene, tx));
    }
    p.section();
    devices(&mut p, track);
    p.open(w, at, tx);
}

pub(super) fn actions(slot: El, track: usize, scene: usize) -> El {
    slot.on_secondary_press(move |w: &mut Window, at, tx| {
        slot_actions(w, track, scene, slot_key(w, track, scene), at, tx);
    })
}

pub(super) fn split(
    cell: Cell,
    w: &Window,
    track: usize,
    scene: usize,
    parts: (El, El),
    state: &str,
    t: &Theme,
) -> El {
    let (drawn, words) = parts;
    let on = selected(w, track, scene);
    let key = format!("select-{}", cell.key);
    let name = format!("Select {}", cell.name);
    let frame = format!("frame-{}", cell.key);
    let trigger = cell
        .view(w, t)
        .size(24., ROW)
        .px(0.)
        .justify_center()
        .fill(t.ground.alpha(0.12))
        .border(0., t.ground)
        .a11y_value(state)
        .description("Launch clip")
        .help("Launch clip")
        .child(drawn);
    let body = row()
        .key(key.clone())
        .role("button")
        .label(name)
        .checked(on)
        .description("Select clip. Double-click to edit.")
        .focusable(true)
        .focus_ring(1.5, -1., t.text)
        .press_on_return()
        .min_w(0.)
        .grow(1.)
        .h(ROW)
        .items_center()
        .pl(4.)
        .hover_fill(t.text.alpha(0.08))
        .child(words)
        .on_press(move |w: &mut Window| select(w, track, scene))
        .on_double_press(move |w: &mut Window, tx: &mut Tx| w.open_slot(track, scene, tx))
        .on_secondary_press(move |w: &mut Window, at, tx| {
            slot_actions(w, track, scene, key.clone(), at, tx);
        });
    let body = crate::dragging::source(body, crate::dragging::Source::Slot((track, scene)));
    row()
        .key(frame)
        .size(TRACK, ROW)
        .items_center()
        .pr(5.)
        .gap(2.)
        .radius(t.edge(4.))
        .border(1., t.ground)
        .fill(t.control)
        .child(trigger)
        .child(body)
}

pub(super) fn scene(button: El, scene: usize) -> El {
    button.on_secondary_press(move |w: &mut Window, at, tx| {
        let mut p = Popup::new(
            &w.labels.scenes[scene],
            format!("scene-{}", w.scene_id(scene)),
        );
        p.add("Launch scene", move |w, _| {
            w.act(Does::LaunchScene(super::short(scene)).into());
        });
        let any = (0..w.size().0).any(|i| w.studio.clip(i, scene).is_some());
        p.item("Place scene at Start", "", any, move |w, tx| {
            w.place_at_start(scene, None, tx);
        });
        p.section();
        p.add("New scene", |w, _| w.act(Command::Edit(Edit::AddScene)));
        p.open(w, at, tx);
    })
}

pub(crate) fn devices(p: &mut Popup, track: usize) {
    p.add("Show devices", move |w, _| w.show_devices(track));
    p.add("Add effect…", move |w, tx| {
        w.show_devices(track);
        w.open_menu(Menu::Add, tx);
    });
}

pub(crate) fn track(header: El, index: usize) -> El {
    header.on_secondary_press(move |w: &mut Window, at, tx| {
        let mut p = Popup::new(
            &w.labels.tracks[index],
            format!("track-{}", w.track_id(index)),
        );
        devices(&mut p, index);
        if w.stage == Stage::Play {
            p.add("Show inputs and sends", move |w, tx| {
                super::routing::reveal(w, index, tx);
            });
        }
        p.add("Mixer controls…", move |w, tx| {
            w.show_devices(index);
            w.open_menu(Menu::Mixer, tx);
        });
        p.section();
        let on = w.studio.plays_on() == Some(index);
        p.item(
            "Play on this track",
            if on { "On" } else { "Off" },
            true,
            move |w, _| w.act(Command::PlayOn((!on).then_some(index))),
        );
        p.add("New track", |w, _| w.act(Command::Edit(Edit::AddTrack)));
        p.open(w, at, tx);
    })
}

fn selection(w: &Window) -> Option<(usize, usize)> {
    let (track, scene, _) = w.gestures.slot?;
    let project = w.studio.project();
    let column = project.tracks.iter().position(|t| t.id == track)?;
    let row = project.scenes.iter().position(|s| s.id == scene)?;
    selected(w, column, row).then_some((column, row))
}

/// This action is saved but cannot be launched, filled or overwritten by a drop.
pub(super) fn unavailable(w: &Window, track: usize, scene: usize, t: &Theme) -> El {
    let slot = row()
        .key(slot_key(w, track, scene))
        .size(TRACK, ROW)
        .px(6.)
        .items_center()
        .fill(t.panel)
        .border(1., t.ground)
        .role("group")
        .focusable(true)
        .focus_ring(1.5, -1., t.text)
        .label(format!(
            "Unavailable action on {} in {}",
            w.labels.tracks[track], w.labels.scenes[scene]
        ))
        .description("This action is kept in the song. Choose another slot.")
        .help("This action is kept in the song. Choose another slot.")
        .child(
            text("Unavailable")
                .font(t.label())
                .color(t.quiet)
                .truncate(),
        );
    actions(crate::drops::unavailable(slot), track, scene)
}

pub(super) fn empty(view: El, w: &Window, track: usize, scene: usize, t: &Theme) -> El {
    let view = actions(view, track, scene);
    if w.stage != Stage::Play
        || w.gestures.live
        || w.studio.slot(track, scene) != project::Slot::Empty
    {
        return view;
    }
    let view = view
        .role("group")
        .focusable(true)
        .focus_ring(1.5, -1., t.text)
        .label(format!(
            "Empty slot on {} in {}",
            w.labels.tracks[track], w.labels.scenes[scene]
        ))
        .description("Use Shift+F10 for clip actions")
        .on_double_press(move |w: &mut Window, tx: &mut Tx| w.open_slot(track, scene, tx));
    crate::dragging::target(
        view,
        w,
        crate::dragging::Destination::Slot((track, scene)),
        t,
    )
}
