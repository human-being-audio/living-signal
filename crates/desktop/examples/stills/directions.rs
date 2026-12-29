//! Compare the same songs in one silent, editable window.

use std::{
    fs, io,
    path::Path,
    time::{Duration, Instant},
};

use super::{
    Chain, Command, Condition, Edit, Format, Placement, Project, Quarters, Rehearsal, Studio,
    Understudies, Window, crowd, first, hits, jam,
};

const PAGES: [&str; 6] = ["New", "Clip", "Break", "Devices", "64 tracks", "Inputs"];

pub(super) fn run(name: &str) {
    let mut flags = name.split('-').skip(1);
    let direction = flags.next().unwrap_or_default();
    let page = flags.next().unwrap_or("clip");
    let selected = PAGES
        .iter()
        .position(|s| s.eq_ignore_ascii_case(page) || (page == "64" && *s == "64 tracks"))
        .unwrap_or(1);
    let hidden = flags.next() == Some("clean");
    let mut rooms = Vec::new();
    let mut pages = Vec::new();
    for name in PAGES {
        let room = Rehearsal::default();
        let window = build(name, &room);
        pages.push((name, window));
        rooms.push(room);
    }
    let (window, current) = desktop::compare(pages, selected, direction, hidden);
    first::rehearse(window, rooms, current);
}

fn build(name: &str, room: &Rehearsal) -> Window {
    let project = match name {
        "New" => Project::default(),
        "Clip" => Project {
            speed: Quarters::whole(174),
            ..Project::default()
        },
        "64 tracks" => crowd(),
        "Devices" => song(),
        "Inputs" => return inputs(room),
        _ => jam(),
    };
    let mut window = Window::new(Studio::new(project, Box::new(room.clone())));
    match name {
        "Clip" => {
            window.first_clip();
            first::phrase(&mut window, false);
            // Let Play work as well as launching the slot.
            let placed = Placement {
                clip: 0,
                length: Quarters::whole(512),
                ..Placement::default()
            };
            window.act(Command::Edit(Edit::Place {
                remove: vec![],
                add: vec![(0, placed)],
            }));
        }
        "Break" => recording(&mut window).expect("short test recording"),
        "Devices" => window.show_devices(5),
        _ => {}
    }
    window
}

/// The first bank of the stress song. Different pan and gain settings
/// make a stuck fader easier to spot. Track six has the long chain.
fn song() -> Project {
    let mut song = crowd();
    song.name = "Session".into();
    song.tracks = song.tracks.iter().take(8).cloned().collect();
    song.scenes = song
        .scenes
        .iter()
        .take(5)
        .cloned()
        .map(|mut scene| {
            scene.slots.truncate(8);
            scene
        })
        .collect();
    let gains = [-1., -4., -9., -6., -12., -3., -7., -18.];
    let pans = [0., 0.12, -0.35, 0.22, 0., 0., 0.45, -0.1];
    for (index, track) in song.tracks.iter_mut().enumerate() {
        track.mix.volume = gains[index];
        track.mix.pan = pans[index];
        track.mix.muted = index == 3;
    }
    song.tracks[7].name = "Vocal chops from the second take".into();
    song
}

/// No input or plug-in from the computer. The rehearsal hears its own
/// output. Remove the soft clipper here so that a peak can reach Over.
fn inputs(room: &Rehearsal) -> Window {
    let mut project = song();
    project.name = "Inputs".into();
    project.master.devices.clear();
    project.master.mix.volume = 6.;
    let track = 7;
    project.tracks[track].name = "Room".into();
    project.tracks[track].devices.clear();
    project.tracks[track].placements.clear();
    for scene in project.scenes.iter_mut() {
        scene.slots[track] = project::Slot::Empty;
    }
    let rack = Understudies::of(&[("Silk", false)], &[]);
    let studio = Studio::new(project, Box::new(room.clone())).with(Box::new(rack.clone()));
    let device = studio.plugins()[0].device();
    let mut window = Window::new(studio);
    let change = Chain::Add {
        at: usize::MAX,
        device,
        control: None,
    };
    window.act(Command::Edit(Edit::Chain { track, change }));
    rack.set(Format::Clap, "Silk", &Condition::Missing);
    let choice = window.studio.choices().first().cloned();
    window.act(Command::Listen { track, choice });
    window.show_devices(track);
    window
}

// The existing synthetic percussion fixture, read by the ordinary importer.
// Give each process its own folder. Never replace an existing file.
fn recording(window: &mut Window) -> io::Result<()> {
    let folder = std::env::temp_dir().join(format!("review-{}", project::Id::new().get()));
    fs::create_dir(&folder)?;
    let path = folder.join("Break.wav");
    let result = load_break(window, &path);
    let file = fs::remove_file(path);
    let dir = fs::remove_dir(folder);
    result.and(file).and(dir)
}

fn load_break(window: &mut Window, path: &Path) -> io::Result<()> {
    let beat = 16_552;
    let mut sound = hits(beat * 8, beat);
    for (part, level) in sound
        .chunks_mut(beat)
        .zip([1., 0.65, 0.4, 0.82, 1., 0.5, 0.75, 0.32])
    {
        for frame in part {
            *frame = [level * frame[0]; 2];
        }
    }
    fs::write(path, sound::write(48_000, &sound))?;
    let onto = project::Onto::At {
        track: 0,
        at: Quarters::ZERO,
    };
    window.act(Command::AddSound {
        path: path.to_owned(),
        onto,
    });
    let start = Instant::now();
    while window.studio.reads() > 0 {
        if start.elapsed() > Duration::from_secs(30) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        window.look();
        std::thread::sleep(Duration::from_millis(2));
    }
    window.look();
    let p = window.studio.project();
    let number = p.tracks[0]
        .placements
        .first()
        .filter(|s| s.at == Quarters::ZERO)
        .ok_or_else(|| io::Error::other("Could not place the break"))?
        .clip;
    let clip = number as usize;
    let mut draft = p.beat_anchors(clip, 0).map_err(io::Error::other)?;
    for i in 1..8 {
        draft
            .insert(Quarters::whole(i), u64::from(i) * 16_552)
            .map_err(io::Error::other)?;
    }
    window.act(Command::Edit(draft.edit().map_err(io::Error::other)?));
    window.show_arrangement();
    window.show_notes(clip, false);
    Ok(())
}
