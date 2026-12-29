use super::{Command, Device, Format, Memory, add, bass, half, studio};

#[test]
fn a_new_plugin_hears_its_state_on_the_first_request_and_again_after_redo() {
    let (mut song, _room, rack) = studio(bass());
    let mut device = half();
    device.settings.insert("state".into(), "YWJj".into());
    song.act(add(device));
    let number = rack.wanted()[0];
    assert_eq!(rack.inside().wanted[0].memory, Some(Memory::of(b"abc")));
    song.act(Command::Undo);
    assert_eq!(rack.wanted(), [0; 0]);
    song.act(Command::Redo);
    assert_eq!(rack.wanted(), [number]);
    assert_eq!(rack.inside().wanted[0].memory, Some(Memory::of(b"abc")));
}

#[test]
fn a_refused_edit_never_reserves_a_worker_or_attaches_its_state() {
    let (mut song, _room, rack) = studio(bass());
    let (mut plain, _other_room, other) = studio(bass());
    let mut wrong = Device::plugin(Format::Clap, "test.keys", "Keys", true);
    wrong.settings.insert("state".into(), "YWJj".into());
    song.act(add(wrong));
    assert_eq!(rack.wanted(), [0; 0]);
    song.act(add(half()));
    plain.act(add(half()));
    assert_eq!(rack.wanted(), other.wanted());
    assert_eq!(rack.inside().wanted[0].memory, None);
}
