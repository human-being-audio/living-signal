//! Sound that never arrived, in the list and on the clip that is made of it.

use rune::{Key, Mods};
use studio::{Command, Gesture};

use super::{coming::listening, open};
use crate::{Desk, until};

/// Three seconds, and after the first of them so much is lost at each place.
fn torn(desk: &mut Desk, places: &[usize]) {
    let launch = Command::Perform(Gesture::LaunchScene(1));
    desk.screen.state.act(launch);
    for lost in places {
        desk.wait(48_000);
        desk.room.lose(*lost);
    }
    desk.wait(96_000);
    desk.click("Stop");
    desk.wait(48_000);
    until(desk, |desk| {
        let studio = &desk.screen.state.studio;
        !studio.finishing_recording() && studio.takes().list[0].lost.is_some()
    });
    // What was said about it meanwhile has been read.
    desk.screen.state.act(Command::Dismiss);
    desk.wait(480);
}

#[test]
fn a_take_says_how_much_it_has_lost_and_where() {
    let mut desk = listening();
    torn(&mut desk, &[14_400, 480]);
    open(&mut desk);
    let about = desk.get("Take 1").description;
    let (_, lost) = about.rsplit_once(" · ").expect("it says more than that");
    // 300 and 10 ms.
    let at = lost.strip_prefix("310 ms lost in 2 places, the first at ");
    let at = at.expect(lost);
    assert!(at.starts_with(|bar: char| bar.is_ascii_digit()), "{at}");
    // The buttons say the same, and it can be seen.
    assert_eq!(desk.get("Discard (take 1)").description, about);
    let [_, top, _, height] = desk.get("Take 1").bounds;
    assert!(height >= 40.0, "{top} {height}");
}

#[test]
fn the_clip_of_a_take_says_how_much_is_missing_in_it() {
    let mut desk = listening();
    desk.click("Show Arrangement");
    torn(&mut desk, &[14_400]);
    let before = desk.screen.state.studio.project().sounds.len();
    desk.click("Capture");
    until(&mut desk, |desk| {
        desk.screen.state.studio.project().sounds.len() > before
    });
    // What is missing in a file is only shown once that has been read.
    until(&mut desk, |desk| {
        desk.clips().iter().any(|clip| clip.contains("lost"))
    });
    let clips = desk.clips();
    let torn: Vec<_> = clips.iter().filter(|clip| clip.contains("lost")).collect();
    assert_eq!(torn.len(), 1, "{clips:?}");
    assert!(torn[0].starts_with("Bass, "), "{torn:?}");
    assert!(torn[0].ends_with(", 300 ms lost"), "{torn:?}");
    // Both what can be read under the pointer and what is read aloud say it.
    let name = torn[0].clone();
    assert!(desk.get(&name).description.starts_with("300 ms lost. "));
    desk.click(&name);
    desk.key(Key::Enter, Mods::default());
    let opened = desk
        .all()
        .into_iter()
        .find(|(name, _)| name.starts_with("Sound "));
    let (sound, _) = opened.expect("the clip is open");
    assert!(sound.ends_with(", 300 ms lost"), "{sound}");
}
