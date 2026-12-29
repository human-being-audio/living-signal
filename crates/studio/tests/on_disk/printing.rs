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
