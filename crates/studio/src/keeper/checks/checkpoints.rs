//! What remains when the full take cannot be kept beside the song.

use super::*;

#[test]
fn a_checkpoint_only_names_the_finished_take_of_that_run() {
    let (folder, song) = (Folder::new(), song());
    let (mut vault, mut work) = (folder.vault(), Work::default());
    let earlier = finished(played(&song, 4), song.clone());
    let now = finished(played(&song, 8), song.clone());
    work.add(edited(&song, waiting(&[&earlier])));
    work.add(Keep::Captured(2, Ok(played(&song, 6)), Some(3_000)));
    assert!(work.write(&mut vault).unwrap().kept);
    let (run, checked) = work.verified.unwrap();
    assert_eq!((run, checked.ran), (2, Some(3_000)));
    // An end arriving late must not claim another run’s perfectly good checkpoint.
    work.add(Keep::Ended(1, waiting(&[&earlier]), Some(earlier.label.id)));
    assert!(work.checkpoints.is_empty());
    work.add(Keep::Captured(
        2,
        Err("cannot keep this take".into()),
        Some(3_500),
    ));
    assert!(
        work.write(&mut vault)
            .unwrap_err()
            .to_string()
            .contains("cannot keep this take")
    );
    work.add(Keep::Ended(
        2,
        waiting(&[&now, &earlier]),
        Some(now.label.id),
    ));
    assert_eq!(
        work.checkpoints.get(&now.label.id),
        Some(&project::VerifiedTake::Earlier(checked))
    );
    assert_eq!(work.checkpoints.len(), 1);
    // A pass with no gestures doesn't turn the previous take into this pass.
    work.add(Keep::Captured(3, Ok(played(&song, 12)), Some(3_000)));
    assert!(work.write(&mut vault).unwrap().kept);
    work.add(Keep::Ended(3, waiting(&[&now, &earlier]), None));
    assert_eq!(
        work.checkpoints.get(&now.label.id),
        Some(&project::VerifiedTake::Earlier(checked))
    );
    work.add(edited(&song, Waiting::default()));
    work.write(&mut vault).unwrap();
    work.retire(&vault, true);
    assert!(work.checkpoints.is_empty());
    assert_eq!(work.verified, None);
}

#[test]
fn a_first_failed_attempt_has_no_checkpoint_and_an_io_error_is_not_a_refusal() {
    let (folder, song) = (Folder::new(), song());
    let (mut vault, mut work) = (folder.vault(), Work::default());
    work.add(edited(&song, Waiting::default()));
    let lost = finished(played(&self::song(), 4), song.clone());
    work.add(Keep::Captured(1, Err("no room".into()), Some(1_000)));
    assert!(
        work.write(&mut vault)
            .unwrap_err()
            .to_string()
            .contains("no room")
    );
    work.add(Keep::Ended(1, waiting(&[&lost]), Some(lost.label.id)));
    assert!(
        work.write(&mut vault)
            .unwrap_err()
            .to_string()
            .contains("removed")
    );
    let newer = finished(played(&song, 8), song.clone());
    work.add(Keep::Ended(
        2,
        waiting(&[&newer, &lost]),
        Some(newer.label.id),
    ));
    assert!(work.write(&mut vault).unwrap().kept);
    let hint = work.unwritable[&lost.label.id].refused.unwrap();
    assert_eq!(hint.reason, project::RefusalReason::Unverified);
    assert_eq!(hint.checkpoint, None);
    assert_eq!(
        crate::takes::refusal(&lost.label, hint),
        "The full take could not be verified. No earlier part was verified."
    );
    for kind in [
        ErrorKind::PermissionDenied,
        ErrorKind::NotFound,
        ErrorKind::StorageFull,
    ] {
        let problem = Unwritten::new(&vault, &lost, &io::Error::from(kind), None);
        assert_eq!(problem.refused, None);
    }
}

#[test]
fn a_number_alone_never_means_the_whole_performance_was_kept() {
    use project::{
        Refusal, RefusalReason, Taken,
        VerifiedTake::{Earlier, Whole},
    };

    let base = song();
    let take = finished(played(&base, 4), base);
    let label = &take.label;
    let full = Taken {
        id: label.id,
        played: label.played,
        ran: label.ran,
    };
    let other = Taken {
        id: Id::new(),
        ..full
    };
    let explain = |checkpoint| {
        crate::takes::refusal(
            label,
            Refusal {
                reason: RefusalReason::TooLarge,
                checkpoint: Some(checkpoint),
            },
        )
    };
    for wrong in [
        Earlier(full),
        Whole(other),
        Whole(Taken {
            played: full.played.wrapping_add(1),
            ..full
        }),
        Whole(Taken {
            ran: Some(90_123),
            ..full
        }),
    ] {
        assert_eq!(
            explain(wrong),
            "The full take was too large to save. No earlier part was verified."
        );
    }
    assert_eq!(
        explain(Earlier(Taken {
            ran: Some(0),
            ..other
        })),
        "The full take was too large to save. An earlier part was verified in a separate recovery copy."
    );
}
