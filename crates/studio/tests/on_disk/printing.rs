use super::*;

#[test]
fn an_export_cannot_make_a_change_in_a_plugin_count_as_saved() {
    let folder = Folder::new("printing");
    let path = folder.0.join("song.song");
    let (mut studio, _room, rack) = studio(bass());
    studio.act(add(half()));
    let number = rack.wanted()[0];
    let first = Memory::of(b"on disk");
    rack.inside().remembers.insert(number, first);
    studio.act(Command::SaveAs(path.clone()));
    assert!(!studio.is_unsaved());
    let offline = Pretend::default();
    offline.start(number, 100);
    rack.inside().offline = Some(offline.clone());
    let next = Memory::of(b"the knob moved");
    rack.inside().remembers.insert(number, next.clone());
    // The export asks for fresh state before the editor's notification gets here.
    let (_, problem) = exported(&mut studio, &folder);
    assert_eq!(problem, None);
    assert_eq!(offline.inside().wanted[0].memory.as_ref(), Some(&next));
    assert!(!studio.is_unsaved(), "a query alone is no edit");
    rack.say(Heard::Remembers(number, next.clone()));
    studio.look();
    assert!(studio.is_unsaved(), "the player still needs to save");
    studio.act(Command::Save);
    assert!(!studio.is_unsaved());
    let memories = open(&path).unwrap().project.plug_in(&mut 1);
    assert_eq!(memories[0].1, next);
}

fn restored_device(folder: &Folder) -> (Studio, Pretend, u64, PathBuf) {
    let path = folder.0.join("restored.song");
    let (mut song, _room, rack) = studio(bass());
    song.act(add(half()));
    let number = rack.wanted()[0];
    rack.inside().remembers.insert(number, Memory::of(b"old"));
    song.act(Command::SaveAs(path.clone()));
    assert!(!song.is_unsaved());
    rack.inside().remembers.clear();
    song.act(Command::Edit(Edit::Chain {
        track: 1,
        change: Chain::Remove(1),
    }));
    assert_eq!(rack.wanted(), [0; 0]);
    song.act(Command::Undo);
    assert_eq!(rack.wanted(), [number]);
    assert_eq!(rack.inside().wanted[0].memory, Some(Memory::of(b"old")));
    // The replacement cannot answer a query while starting. The final
    // settings of the worker it replaced are already in the inbox.
    rack.say(Heard::Remembers(number, Memory::of(b"last turn")));
    (song, rack, number, path)
}

#[test]
fn immediate_save_after_undo_keeps_the_final_turn_without_a_window_frame() {
    let folder = Folder::new("immediate-save");
    let (mut song, rack, _, path) = restored_device(&folder);
    song.act(Command::Save);
    assert_eq!(song.problem(), None);
    let saved = open(&path).unwrap().project.plug_in(&mut 1);
    assert_eq!(saved[0].1, Memory::of(b"last turn"));
    assert!(!song.is_unsaved());
    song.look();
    assert!(!song.is_unsaved());
    song.act(Command::Open(path));
    assert_eq!(
        rack.inside().wanted[0].memory,
        Some(Memory::of(b"last turn"))
    );
}

#[test]
fn immediate_export_after_undo_hears_the_final_turn_and_leaves_it_unsaved() {
    let folder = Folder::new("immediate-export");
    let (mut song, rack, number, path) = restored_device(&folder);
    let offline = Pretend::default();
    offline.start(number, 100);
    rack.inside().offline = Some(offline.clone());
    let (_, why) = exported(&mut song, &folder);
    assert_eq!(why, None);
    assert_eq!(
        offline.inside().wanted[0].memory,
        Some(Memory::of(b"last turn"))
    );
    assert!(song.is_unsaved());
    assert_eq!(
        open(&path).unwrap().project.plug_in(&mut 1)[0].1,
        Memory::of(b"old")
    );
}

#[test]
fn immediate_save_puts_a_fresh_reply_after_the_unread_turn() {
    let folder = Folder::new("immediate-later");
    let (mut song, rack, number, path) = restored_device(&folder);
    rack.inside()
        .remembers
        .insert(number, Memory::of(b"later turn"));
    song.act(Command::Save);
    song.look();
    assert!(!song.is_unsaved());
    assert_eq!(
        open(&path).unwrap().project.plug_in(&mut 1)[0].1,
        Memory::of(b"later turn")
    );
}
