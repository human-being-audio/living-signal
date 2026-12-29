use project::{History, Project};

fn renamed(name: &str) -> impl FnOnce(&mut Project) + '_ {
    move |project| project.name = name.into()
}

fn names(history: &mut History) -> Vec<String> {
    let mut names = vec![history.now().name.clone()];
    while history.undo() {
        names.push(history.now().name.clone());
    }
    names
}

#[test]
fn one_gesture_is_one_step_back() {
    let mut history = History::new(Project::default());
    assert!(!history.undo() && !history.redo());
    history.edit("Rename", renamed("one"));
    history.edit("Rename", |project| {
        renamed("two")(project);
        project.scenes.push(project::Row::default());
    });
    assert_eq!(history.undo_name(), Some("Rename"));
    assert!(history.undo());
    assert_eq!(
        (history.now().name.as_str(), history.now().scenes.len()),
        ("one", 0)
    );
    assert!(history.redo());
    assert_eq!(
        (history.now().name.as_str(), history.now().scenes.len()),
        ("two", 1)
    );
    assert_eq!(names(&mut history), ["two", "one", ""]);
}

#[test]
fn a_new_edit_forgets_what_was_undone() {
    let mut history = History::new(Project::default());
    history.edit("Rename", renamed("one"));
    history.edit("Rename", renamed("two"));
    history.undo();
    history.edit("Rename", renamed("three"));
    assert!(!history.redo());
    assert_eq!(names(&mut history), ["three", "one", ""]);
}

#[test]
fn an_edit_that_changes_nothing_is_no_step() {
    let mut history = History::new(Project::default());
    history.edit("Rename", renamed("one"));
    history.undo();
    history.edit("Nothing", |_| {});
    assert!(history.redo(), "what was undone is still there");
    assert_eq!(names(&mut history), ["one", ""]);
}

#[test]
fn unsaved_work_is_known_even_after_undoing_past_the_save() {
    let mut history = History::new(Project::default());
    assert!(!history.is_unsaved());
    history.edit("Rename", renamed("one"));
    assert!(history.is_unsaved());
    history.saved();
    assert!(!history.is_unsaved());
    history.undo();
    assert!(history.is_unsaved());
    history.redo();
    assert!(!history.is_unsaved(), "back to what is on disk");
}

#[test]
fn a_long_session_keeps_the_latest_steps() {
    let mut history = History::new(Project::default());
    for n in 0..History::STEPS + 10 {
        history.edit("Rename", renamed(&n.to_string()));
    }
    let names = names(&mut history);
    assert_eq!(names.len(), History::STEPS + 1);
    assert_eq!(names.last().unwrap(), "9");
}

#[test]
fn where_undo_and_redo_lead_is_known_before() {
    let mut history = History::new(Project::default());
    assert_eq!((history.before(), history.after()), (None, None));
    history.edit("Rename", renamed("one"));
    history.edit("Tidy", renamed("two"));
    assert_eq!(history.before().unwrap().name, "one");
    assert_eq!(history.redo_name(), None);
    history.undo();
    assert_eq!(history.after().unwrap().name, "two");
    assert_eq!(history.redo_name(), Some("Tidy"));
}

#[test]
fn a_song_that_is_on_no_disk_is_unsaved_from_the_start() {
    let named = Project {
        name: "jam".into(),
        ..Project::default()
    };
    let mut history = History::never_saved(named);
    assert!(history.is_unsaved());
    assert_eq!(history.undo_name(), None);
    history.saved();
    assert!(!history.is_unsaved());
}

#[test]
fn each_step_keeps_its_identity_in_both_directions_and_across_a_save() {
    let mut history = History::new(Project::default());
    assert_eq!((history.undo_step(), history.redo_step()), (None, None));

    history.edit("Rename", renamed("one"));
    let first = history.undo_step().expect("a first step");
    assert_ne!(first, project::Id::NOBODY);
    history.go_on(renamed("two"));
    assert_eq!(history.undo_step(), Some(first));
    assert_eq!(history.undo_name(), Some("Rename"));

    history.edit("Tidy", renamed("three"));
    let second = history.undo_step().expect("another step");
    assert_ne!(second, first);
    let saved = history.now().clone();
    assert!(history.undo());
    history.saved_as(saved);
    history.everywhere(|project| project.name.push('!'));
    history.edit("Nothing", |_| {});
    assert_eq!(
        (history.undo_step(), history.undo_name()),
        (Some(first), Some("Rename"))
    );
    assert_eq!(
        (history.redo_step(), history.redo_name()),
        (Some(second), Some("Tidy"))
    );
    assert!(history.undo());
    assert_eq!(history.undo_step(), None);
    assert_eq!(history.redo_step(), Some(first));
    assert!(history.redo());
    assert_eq!(history.undo_step(), Some(first));
    assert_eq!(history.redo_step(), Some(second));
    assert!(history.redo());
    assert_eq!(
        (history.undo_step(), history.undo_name()),
        (Some(second), Some("Tidy"))
    );
    assert_eq!(history.redo_step(), None);
    assert_eq!(history.now().name, "three!");
}

#[test]
fn even_the_same_edit_gets_a_new_identity_after_undo_or_in_another_history() {
    let original = Project::default();
    let mut history = History::new(original.clone());
    let rename = |history: &mut History| {
        history.edit("Rename", renamed("one"));
        assert_eq!(history.undo_name(), Some("Rename"));
        assert_eq!((history.redo_name(), history.redo_step()), (None, None));
        history.undo_step().expect("a change")
    };
    let first = rename(&mut history);
    assert!(history.undo());
    let replacement = rename(&mut history);
    assert_ne!(first, replacement);
    let another = rename(&mut History::new(original));
    assert_ne!(first, another);
    assert_ne!(replacement, another);
}

#[test]
fn something_outside_the_project_can_be_a_step_too() {
    let mut history = History::new(Project::default());
    history.edit("Rename", renamed("one"));
    let step = history.note("Discard take");
    assert_eq!(history.undo_name(), Some("Discard take"));
    assert_eq!(history.undo_step(), Some(step));
    assert!(history.undo());
    // Only the step has gone.
    assert_eq!(history.now().name, "one");
    assert_eq!(history.undo_name(), Some("Rename"));
    assert!(history.redo());
    assert_eq!(history.undo_step(), Some(step));
    history.undo();
    history.edit("Rename", renamed("two"));
    assert!(!history.redo(), "like any other step");
    assert_eq!(names(&mut history), ["two", "one", ""]);
}

#[test]
fn a_version_that_never_was_is_offered_only_if_nothing_else_fits() {
    let mut history = History::new(Project::default());
    history.edit("Rename", renamed("one"));
    history.edit("Rename", renamed("two"));
    let base = Project {
        name: "base".into(),
        ..Project::default()
    };
    // An earlier version will do.
    history.offer(&base, |project| {
        project.name == "one" || project.name == "base"
    });
    // Even that one wouldn't.
    history.offer(&base, |_| false);
    assert_eq!(history.undo_name(), Some("Rename"));
    history.offer(&base, |project| project.name == "base");
    assert_eq!(history.now().name, "two");
    assert_eq!(names(&mut history), ["two", "base", "two", "one", ""]);
}
