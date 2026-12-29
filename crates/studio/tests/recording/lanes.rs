//! The tape includes the count-in, then four turns of the loop.
#[path = "render_lanes.rs"]
mod renders;

use super::{
    Command, Folder, Project, Quarters, Studio, VOCALS, beats, capture_by, fs, ids, is_exact,
    killed, looped, read, take, voice,
};

pub(super) fn check(studio: &Studio, folder: &Folder, first: usize) {
    let song = studio.project();
    assert_eq!(song.comps.len(), 1);
    let clip = &song.clips[song.tracks[VOCALS].placements[0].clip as usize];
    let (group, member) = song.take_lanes(clip.id).expect("passes of the vocal");
    assert_eq!(group.members.len(), 1);
    assert_eq!(group.length, beats(4));
    assert_eq!(group.picks, [project::Pick::new(beats(0), 2)]);
    assert_eq!(member.lanes.len(), 4);
    let file = song
        .sound(clip.sounds[0].reading.sound)
        .expect("a recording");
    let path = ["vault", "next"]
        .into_iter()
        .flat_map(|name| folder.files(name, "wav"))
        .find(|p| sound::hash(&fs::read(p).expect("a WAV")) == file.hash)
        .expect("kept");
    let origin = file.recorded.expect("tape origin").1;
    let recorded = read(&path);
    let input = voice();
    let short = Quarters::from_ratio(8, 5).expect("a short pass");
    for (i, lane) in member.lanes.iter().enumerate() {
        let from = [96_000, 192_000, 288_000, 384_000][i];
        let to = [192_000, 288_000, 384_000, 422_400][i];
        assert_eq!(lane.pass, i as u64);
        assert_eq!(lane.sound, file.id);
        assert_eq!(
            (lane.at, lane.end),
            (beats(0), if i == 3 { short } else { beats(4) })
        );
        assert_eq!(i64::try_from(lane.from).expect("begin") + origin, from);
        assert_eq!(i64::try_from(lane.to).expect("end") + origin, to);
        let offset = usize::try_from(lane.from).expect("in the WAV");
        let start = usize::try_from(from).expect("input") + first;
        // Leave the last in-flight block out of the input comparison.
        let frames = if i == 3 { 24_000 } else { 96_000 };
        assert!(
            recorded[offset..][..frames]
                .iter()
                .zip(&input[start..][..frames])
                .all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits)),
            "pass {i}"
        );
    }
}

#[test]
fn all_passes_return_on_their_own_frames_even_after_recovery() {
    for resume in [false, true] {
        let folder = Folder::new("lanes-keep");
        let (mut studio, _room, first) = looped(&folder);
        let id = take(&studio);
        if resume {
            assert!(studio.settle());
            studio = killed(studio, &folder, "next").0;
        }
        capture_by(&mut studio, Command::Capture);
        is_exact(&studio, &folder, first, 2);
        check(&studio, &folder, first);
        assert_eq!(ids(&studio), []);
        let text = studio.project().to_text();
        assert!(text.contains("take-lanes"));
        assert_eq!(Project::from_text(&text).unwrap().to_text(), text);
        studio.act(Command::Undo);
        assert!(studio.project().comps.is_empty());
        assert_eq!(ids(&studio), [id]);
        studio.act(Command::Redo);
        check(&studio, &folder, first);
        assert_eq!(ids(&studio), []);
    }
}

#[test]
fn capture_immediately_after_stop_gathers_both_microphones() {
    let folder = Folder::new("lanes-stop");
    let (mut studio, room) = super::kept(&folder);
    studio.act(Command::Edit(project::Edit::AddTrack));
    super::super::listen(&mut studio, VOCALS + 1);
    super::repeat(&mut studio);
    let first = super::sing_along(&mut studio, &room, &folder, super::TENTHS);
    studio.act(Command::Stop);
    super::until(&mut studio, |s| {
        if s.waiting_takes().next().is_none() {
            room.wait(480);
        }
        s.can_capture() && s.waiting_takes().next().is_some()
    });
    let id = take(&studio);
    studio.act(Command::Capture);
    assert!(studio.is_capturing());
    assert_eq!(studio.take_on_its_way(), Some(id));
    assert!(!studio.can_capture());
    super::until(&mut studio, |s| !s.is_capturing());
    assert_eq!(studio.problem(), None);
    let song = studio.project();
    assert_eq!(song.comps.len(), 2, "linking is a separate decision");
    let mut origins = vec![];
    for track in [VOCALS, VOCALS + 1] {
        let clip = &song.clips[song.tracks[track].placements[0].clip as usize];
        let (group, member) = song.take_lanes(clip.id).unwrap();
        assert_eq!((group.members.len(), member.lanes.len()), (1, 4));
        let file = song.sound(member.lanes[0].sound).unwrap();
        let from = member.lanes[2].from;
        assert_eq!(
            clip.sounds[0].reading.to.unwrap().as_whole(),
            Some(from + 96_000)
        );
        origins.push(file.recorded.unwrap());
    }
    assert_eq!(origins[0], origins[1]);
    is_exact(&studio, &folder, first, 2);
    assert_eq!(ids(&studio), []);
}

#[test]
fn offsets_on_the_track_apply_only_once_to_every_pass() {
    for (nudge, delta) in [(10_000, 480_i64), (-10_000, -480)] {
        let folder = Folder::new("lanes-offset");
        let (mut studio, room) = super::kept(&folder);
        studio.act(Command::Nudge {
            track: VOCALS,
            microseconds: nudge,
        });
        super::loop_along(&mut studio, &room, &folder);
        capture_by(&mut studio, Command::Capture);
        let song = studio.project();
        let lanes = &song.comps[0].members[0].lanes;
        assert_eq!(lanes.len(), 4);
        for (lane, at) in lanes.iter().zip([96_000, 192_000, 288_000, 384_000]) {
            let file = song.sound(lane.sound).unwrap();
            let from = file.recorded.unwrap().1 + i64::try_from(lane.from).unwrap();
            assert_eq!(from, at + delta, "pass {}, nudge {nudge}", lane.pass);
        }
    }
}
