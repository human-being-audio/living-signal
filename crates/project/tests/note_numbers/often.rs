//! Many edits in a row, chosen by chance.

use super::*;

/// Whatever is done to a song, its notes can be told apart.
#[test]
fn a_thousand_edits_leave_no_two_notes_with_one_number() {
    let mut song = song();
    // Any numbers do, as long as they are the same ones each time.
    let mut seed = 7_u64;
    let mut roll = |sides: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        usize::try_from(seed >> 33).expect("31 bits") % sides
    };
    let mut done = [0; 6];
    for _ in 0..1_000 {
        let clip = roll(song.now().clips.len());
        let all = &song.now().clips[clip];
        let chosen: Vec<_> = all
            .notes
            .iter()
            .filter(|_| roll(3) == 0)
            .map(|on| Hit {
                clip: all.id,
                note: on.clone(),
            })
            .collect();
        let kind = roll(6);
        let edit = match kind {
            0 => {
                let key = u8::try_from(roll(128)).expect("a key");
                let at = i64::try_from(roll(8)).expect("a beat");
                Ok(add(clip, note(at, key)))
            }
            1 => song.now().chord(&chosen, Chord::Delete),
            2 => {
                let keys = i64::try_from(roll(9)).expect("a few") - 4;
                let by = q(i64::try_from(roll(9)).expect("a few") - 4, 4);
                song.now().chord(&chosen, Chord::Move { by, keys })
            }
            3 if all.notes.len() < 60 && all.length < q(64, 1) => song
                .now()
                .chord(&chosen, Chord::Duplicate { step: q(1, 4) }),
            4 => song.now().copy_notes(&chosen).and_then(|copied| {
                let at = q(i64::try_from(roll(8)).expect("a beat"), 1);
                song.now().paste_notes(&copied, all.id, at)
            }),
            5 if roll(2) == 0 => {
                song.undo();
                continue;
            }
            _ => {
                song.redo();
                continue;
            }
        };
        let Ok(edit) = edit else { continue };
        let was = notes(&song.now().clips[clip]);
        let used = song.now().clips[clip].numbers;
        apply(&mut song, &edit);
        done[kind] += 1;
        let now = notes(&song.now().clips[clip]);
        let mut numbers: Vec<_> = now.iter().map(|on| on.0).collect();
        numbers.dedup();
        assert_eq!(numbers.len(), now.len(), "{edit:?}");
        let is_old = |number| was.iter().any(|on| on.0 == number);
        assert!(numbers.iter().all(|&on| on > used || is_old(on)));
        assert!(!numbers.contains(&0) && !numbers.contains(&u32::MAX));
        if let Edit::Chord(plan) = &edit {
            let there = &song.now().clips[clip].notes;
            for hit in plan.after() {
                let found = there.iter().find(|on| on.number == hit.note.number);
                assert_eq!(found, Some(&hit.note));
            }
        }
    }
    assert!(done[..5].iter().all(|&count| count > 10), "{done:?}");
}
