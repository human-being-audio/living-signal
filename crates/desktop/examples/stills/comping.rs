//! Two microphones on the same simulated input clock. No sound card.

use std::{thread, time::Duration};

use desktop::Window;
use project::{Edit, Region, TakeEdit};
use studio::{Command, Rehearsal, Studio};
use timing::Quarters;

fn feed(window: &mut Window, room: &Rehearsal, blocks: u32) {
    let mut noise = 5_u32;
    let mut side = || {
        noise = noise.wrapping_mul(22_695_477).wrapping_add(1);
        f32::from(u16::try_from(noise >> 16).expect("16 bits")) / 32_768.0 - 1.0
    };
    for i in 0..blocks {
        let phase = u16::try_from((i * 7) % 117).expect("within one swell");
        let level = (1.0 - (f32::from(phase) - 54.0).abs() / 42.0).max(0.03);
        let block: Vec<_> = (0..960).map(|_| [side() * level, side() * level]).collect();
        if i == 116 {
            room.lose(3840);
        }
        room.feed(&block);
        window.look();
    }
}

pub(super) fn still(crowded: bool) -> Window {
    let mut song = if crowded {
        desktop::crowd()
    } else {
        super::arranged()
    };
    song.speed = Quarters::whole(120);
    song.tracks[0].name = "Vocal".into();
    song.tracks[1].name = "Room".into();
    let room = Rehearsal::default();
    let mut window = Window::new(Studio::new(song, Box::new(room.clone())));
    for track in [0, 1] {
        let choice = window.studio.choices().get(track).cloned();
        window.act(Command::Listen { track, choice });
        window.look();
    }
    let q = Quarters::whole;
    window.act(Command::Edit(Edit::Loop(Region {
        at: q(0),
        length: q(4),
        on: true,
    })));
    window.act(Command::PlayFrom(q(0)));
    feed(&mut window, &room, if crowded { 752 } else { 351 });
    window.act(Command::Stop);
    super::listen(&mut window, &room, 25);
    window.act(Command::Capture);
    while window.studio.is_capturing() || window.studio.reads() > 0 {
        thread::sleep(Duration::from_millis(2));
        window.look();
    }
    let p = window.studio.project();
    let id = |i: usize| p.comps[i].members[0].clip;
    let (clip, other) = (id(0), id(1));
    let index = p
        .clips
        .iter()
        .position(|c| c.id == clip)
        .expect("recorded clip");
    for change in [
        TakeEdit::Link { other },
        TakeEdit::Pick {
            pass: 0,
            start: q(1),
            end: q(3),
        },
        TakeEdit::Fade {
            join: q(1),
            frames: 256,
        },
    ] {
        let edit = window
            .studio
            .project()
            .comp_edit(clip, q(0), window.studio.sample_rate(), change)
            .expect("linked passes with room for a fade");
        window.act(Command::Edit(edit));
    }
    window.show_arrangement();
    window.show_take_lanes(index);
    window
}
