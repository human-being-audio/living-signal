//! Poll a worker without adding input, or advance the rehearsal by whole blocks.
use super::{Duration, Instant, Rehearsal, Studio};

/// Look until something is so.
pub(super) fn until(studio: &mut Studio, is_so: impl Fn(&Studio) -> bool) {
    let began = Instant::now();
    while !is_so(studio) {
        studio.look();
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "it takes for ever"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub(super) fn wait(studio: &mut Studio, room: &Rehearsal, frames: usize) {
    for _ in 0..frames / 4_800 {
        room.wait(4_800);
        studio.look();
    }
}
