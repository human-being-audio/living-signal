//! An automation value is binary64. A number in a future field is still JSON.
use project::{Clip, Note, Placement, Project, Track};
use timing::Quarters;

const EVERYTHING: &str = include_str!("songs/4-everything.json");
const LARGE: &str = "18446744073709551617";
const DECIMAL: &str = "0.123456789012345678901234567890123456789";

fn with_future(value: &str) -> String {
    format!(r#"{{"format":"song","version":4,"future":{value}}}"#)
}

#[test]
fn every_bit_of_a_plain_plugin_lane_survives_reopening() {
    let mut project = Project::from_text(EVERYTHING).unwrap();
    assert_eq!(project.controls[2].setting(), Some(4_000_000_007));
    for value in [
        12.0_f64 / 127.0,
        -0.0,
        f64::from_bits(1),
        f64::MIN_POSITIVE,
        f64::MAX,
        f64::MIN,
        1.0_f64.next_up(),
        -1.0 / 3.0,
    ] {
        project.controls[2].steps[0].value = value;
        let saved = project.to_text();
        let read = Project::from_text(&saved).unwrap();
        assert_eq!(
            read.controls[2].steps[0].value.to_bits(),
            value.to_bits(),
            "{value}"
        );
    }
}

#[test]
fn future_numbers_in_a_song_and_plugin_are_still_numbers() {
    let numbers = format!("[{LARGE},-{LARGE},{DECIMAL},1e+700]");
    let with_settings = EVERYTHING.replace(
        r#""state": "AAECAw==""#,
        &format!(r#""state":"AAECAw==","future":{numbers}"#),
    );
    let file = with_settings.replacen('{', &format!(r#"{{"future":{numbers},"#), 1);
    let project = Project::from_text(&file).unwrap();
    let saved = project.to_text();
    let again = Project::from_text(&saved).unwrap();
    for value in [
        &again.unknown["future"],
        &again.tracks[1].devices[0].settings["future"],
    ] {
        assert_eq!(value.to_string(), numbers);
    }
    assert_eq!(again.tracks[1].devices[0].settings["state"], "AAECAw==");
}

#[test]
fn mending_something_else_keeps_the_full_number() {
    let damaged = with_future(LARGE).replace(r#""version":4"#, r#""version":4,"name":true"#);
    let opened = Project::read(&damaged).unwrap();
    assert_ne!(opened.mended, Vec::<String>::new());
    assert_eq!(opened.project.unknown["future"].to_string(), LARGE);
}

#[test]
fn a_number_on_a_pad_cannot_silence_its_action() {
    let original = Project::from_text(EVERYTHING).unwrap();
    let file = EVERYTHING.replace(
        r#""does": "play_or_stop""#,
        &format!(r#""does":"play_or_stop","future":{LARGE}"#),
    );
    let read = Project::from_text(&file).unwrap();
    assert_eq!(read.mappings, original.mappings);
    let saved = read.to_text();
    assert!(saved.contains(LARGE));
}

#[test]
fn a_real_field_name_cannot_impersonate_a_number() {
    for key in [
        "$serde_json::private::Number",
        r"\u0024serde_json::private::\u004Eumber",
    ] {
        for value in [r#""123""#, r#""1,\"version\":99""#, "false"] {
            let file = with_future(&format!(r#"{{"{key}" :{value}}}"#));
            let why = Project::read(&file).unwrap_err();
            assert!(
                why.to_string().contains("$serde_json::private::Number"),
                "{why}"
            );
        }
    }
}

#[test]
fn escaped_quotes_and_reserved_looking_text_remain_text() {
    let text = r#"{"$serde_json::private::NumberX":"\"$serde_json::private::Number\":1","$serde_json::private::RawValue":"[0]","$":"$serde_json::private::Number","quote\"$serde_json::private::Number":"123"}"#;
    let project = Project::from_text(&with_future(text)).unwrap();
    let reopened = Project::from_text(&project.to_text()).unwrap();
    let actual = &reopened.unknown["future"];
    assert_eq!(
        actual["$serde_json::private::NumberX"],
        r#""$serde_json::private::Number":1"#
    );
    assert_eq!(actual["$serde_json::private::RawValue"], "[0]");
    assert_eq!(actual["$"], "$serde_json::private::Number");
}

#[test]
fn long_numeric_fields_count_toward_a_shared_copy_limit() {
    let one = Quarters::whole(1);
    let keys = Clip {
        length: one,
        notes: vec![Note {
            key: 60,
            length: one,
            ..Note::default()
        }],
        ..Clip::default()
    };
    let part = Placement {
        length: Quarters::whole(1_024),
        ..Placement::default()
    };
    let project = Project {
        clips: vec![keys].into(),
        tracks: vec![Track {
            placements: vec![part],
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    };
    let number = format!("0.{}", "1".repeat(16_384));
    let file = project
        .to_text()
        .replace(r#""key": 60"#, &format!(r#""key":60,"future":[{number}]"#));
    let loaded = Project::from_text(&file).unwrap();
    let first = loaded.tracks[0].placements[0];
    loaded
        .make_scene(&[(0, first)])
        .expect_err("more than 16 MiB of digits");
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn recovery_keeps_future_digits_and_the_take() {
    use project::{Unsaved, Vault};
    let path = std::env::temp_dir().join(format!("numbers-{}", project::Id::new().get()));
    std::fs::create_dir(&path).unwrap();
    let vault = Vault::open(&path).unwrap();
    let mut take = Project::from_text(EVERYTHING).unwrap();
    take.controls[2].steps[0].value = 12.0 / 127.0;
    let unsaved = Unsaved {
        project: Project::from_text(&with_future(LARGE)).unwrap(),
        before: None,
        take: Some(take),
        taken: None,
        takes: vec![],
        path: None,
        revision: None,
        sounds: [].into(),
        tapes: [].into(),
    };
    vault.keep(&unsaved).unwrap();
    let song = path.join("test.song");
    project::save(&song, &unsaved.project).unwrap();
    let before = std::fs::read(&song).unwrap();
    let mut bad = unsaved;
    bad.sounds
        .insert("$serde_json::private::Number".into(), "123".into());
    vault.keep(&bad).unwrap_err();
    bad.sounds.clear();
    bad.project
        .unknown
        .insert("$serde_json::private::Number".into(), "123".into());
    vault.keep(&bad).unwrap_err();
    project::save(&song, &bad.project).unwrap_err();
    assert_eq!(std::fs::read(&song).unwrap(), before);
    drop(vault);
    let other = Vault::open(&path).unwrap();
    let recovered = other.lost()[0].read().unwrap();
    drop(other);
    std::fs::remove_dir_all(path).unwrap();
    assert_eq!(recovered.project.unknown["future"].to_string(), LARGE);
    assert_eq!(
        recovered.take.unwrap().controls[2].steps[0].value.to_bits(),
        (12.0_f64 / 127.0).to_bits()
    );
}

#[test]
fn every_sixteen_bit_controller_position_keeps_its_plain_value_on_reopening() {
    let mut project = Project::from_text(EVERYTHING).unwrap();
    let top = f64::from(u16::MAX);
    project.controls[2].steps = (0..=u16::MAX)
        .map(|i| project::Step::new(Quarters::whole(i.into()), f64::from(i) / top))
        .collect();
    let saved = Project::from_text(&project.to_text()).unwrap();
    let points = &saved.controls[2].steps;
    assert_eq!(points.len(), 65_536);
    for (index, step) in (0..=u16::MAX).zip(points) {
        assert_eq!(step.at, Quarters::whole(index.into()));
        assert_eq!(
            step.value.to_bits(),
            (f64::from(index) / top).to_bits(),
            "position {index}"
        );
    }
}
