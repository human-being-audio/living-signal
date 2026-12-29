//! Borrow the accents of the drums for a bass phrase.
use super::{Note, Quarters, Velocity, Window, accented, after};

pub(super) fn groove(menu: bool) -> Window {
    let mut song = accented();
    let lilt = [0, 5, -1, 4, 0, 3, 0, 4, -2, 6, 0, 4, 1, 3, -2, 5];
    let accents = [
        96, 32, 65, 41, 88, 36, 75, 34, 93, 37, 69, 46, 87, 33, 74, 48,
    ];
    song.clips[2].notes = (0_u8..16)
        .zip(lilt)
        .zip(accents)
        .map(|((step, by), velocity)| Note {
            at: Quarters::new(16 * i64::from(step) + by, 64)
                .expect("a sixteenth with a small offset"),
            key: 36,
            length: Quarters::new(1, 16).expect("a short note"),
            velocity: Velocity::from_7_bits(velocity),
            ..Note::default()
        })
        .collect();
    let mut window = after(song, &[]);
    window.show_notes(2, true);
    window.copy_groove();
    window.show_notes(3, true);
    if menu {
        window.show_note_actions();
    } else {
        window.show_groove();
    }
    window
}
