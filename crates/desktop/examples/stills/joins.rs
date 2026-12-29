//! Two generated files on the same track. No audio device is opened.
use super::{Command, Edit, Placement, Quarters, Window, sounding_for};

pub(super) fn still(preview: bool) -> Window {
    let mut window = sounding_for(false, false).expect("room for the files");
    let song = window.studio.project();
    let old = song.tracks[0].placements[0];
    let a = Placement {
        length: Quarters::whole(4),
        ..old
    };
    let b = Placement {
        at: Quarters::whole(4),
        length: Quarters::whole(12),
        offset: Quarters::whole(if preview { 0 } else { 4 }),
        clip: song
            .clips
            .iter()
            .position(|clip| {
                clip.sounds
                    .iter()
                    .any(|cut| cut.reading.sound == song.sounds[1].id)
            })
            .and_then(|i| u32::try_from(i).ok())
            .expect("the other recording"),
        ..Placement::default()
    };
    window.act(Command::Edit(Edit::Place {
        remove: vec![(0, old)],
        add: vec![(0, a), (0, b)],
    }));
    window.look();
    if preview {
        window.show_crossfade(0);
    } else {
        let project = window.studio.project();
        let placed = &project.tracks[0].placements;
        let edit = project
            .crossfade(&[(0, placed[0]), (0, placed[1])], 48_000)
            .expect("a pair of takes")
            .edit(40_000)
            .expect("a long transition");
        window.act(Command::Edit(edit));
        window.look();
        let song = window.studio.project();
        let clip = song.tracks[0].placements[0].clip;
        window.show_notes(clip as usize, false);
    }
    window
}
