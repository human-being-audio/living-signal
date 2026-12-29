//! Performs a short jam at 174 BPM, captures it, replays the take and
//! exports its stems.
//!
//! `cargo run --release -p headless --example jam -- <folder>`

#![expect(clippy::print_stdout, reason = "printing is what this example is for")]

use std::{error::Error, fs, path::PathBuf};

use headless::{Frame, Quantize, Session, Setup, export, jam};
use model::{Action, Clip, ClipId, Note, Placement, Scene, Song};
use timing::{Quarters, Tempo, TempoMap};

const RATE: u32 = 48_000;
const BARS: i64 = 24;

fn sixteenths(count: i64) -> Result<Quarters, Box<dyn Error>> {
    Quarters::new(count, 4).ok_or_else(|| "a sixteenth is a real length".into())
}

fn clip(length: i64, notes: &[(i64, i64, u8)]) -> Result<Clip, Box<dyn Error>> {
    let note = |&(at, length, key)| -> Result<Note, Box<dyn Error>> {
        Ok(Note {
            at: sixteenths(at)?,
            length: sixteenths(length)?,
            key,
            ..Note::default()
        })
    };
    Ok(Clip::new(
        sixteenths(length)?,
        notes.iter().map(note).collect::<Result<_, _>>()?,
    )?)
}

fn song() -> Result<Song, Box<dyn Error>> {
    let clips = vec![
        clip(16, &[(0, 1, 36), (10, 1, 36)])?,
        clip(32, &[(0, 6, 29), (6, 8, 32), (16, 14, 27)])?,
        clip(16, &[(0, 1, 36), (3, 1, 36), (10, 1, 36), (13, 1, 36)])?,
        clip(16, &[(0, 3, 41), (3, 3, 44), (6, 10, 39)])?,
    ];
    let whole = |clip| -> Result<_, Box<dyn Error>> {
        let (at, length) = (Quarters::ZERO, sixteenths(16 * BARS)?);
        Ok(vec![Placement {
            rolls: timing::Rolls::default(),
            clip: ClipId::new(clip),
            at,
            length,
            offset: Quarters::ZERO,
        }])
    };
    let tempo = Tempo::new(RATE, 174, 1).ok_or("a real tempo")?;
    let tempo = TempoMap::steady(tempo)?;
    Ok(Song::new(tempo, clips, vec![whole(0)?, whole(1)?])?)
}

fn wav(frames: &[Frame]) -> Result<Vec<u8>, Box<dyn Error>> {
    let bytes = u32::try_from(frames.len() * 4)?;
    let mut file = vec![];
    file.extend(b"RIFF");
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend([1_u16, 2].map(u16::to_le_bytes).concat());
    file.extend([RATE, RATE * 4].map(u32::to_le_bytes).concat());
    file.extend([4_u16, 16].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend(bytes.to_le_bytes());
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the sample is limited to 16 bits first"
    )]
    let sample = |sample: &f32| ((sample.clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes();
    file.extend(frames.iter().flatten().flat_map(sample));
    Ok(file)
}

fn render_to(session: &mut Session, frame: i64) -> Result<(), Box<dyn Error>> {
    while session.next().get() < frame {
        session.render(u32::try_from((frame - session.next().get()).min(256))?)?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let folder = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/jam".into()),
    );
    fs::create_dir_all(&folder)?;
    let song = song()?;
    let tempo = song.tempo().clone();
    let launch = |clip| Action::Launch(ClipId::new(clip));
    let mut live = Session::new(song, jam([0, 0]), Setup::default())?;
    // When each gesture is made, in sixteenths of the song as it is heard.
    for (at, name, scene, quantize) in [
        (
            92,
            "drop, in good time",
            vec![launch(2), launch(3)],
            Quantize::Bar,
        ),
        (
            191,
            "breakdown, a sixteenth before the bar",
            vec![Action::Leave, Action::Stop],
            Quantize::Bar,
        ),
        (236, "drop again", vec![launch(2), launch(3)], Quantize::Bar),
        (
            310,
            "back to the arrangement",
            vec![Action::BackToArrangement; 2],
            Quantize::Off,
        ),
    ] {
        let heard = tempo.frame_at(sixteenths(at)?)?.get() + i64::from(live.wait().get());
        render_to(&mut live, heard)?;
        let landed = live.launch(&Scene(scene), quantize)?;
        if name == "drop again" {
            live.turn(0, 1.0, quantize)?;
            println!("oversampling on, with the drop");
        }
        let sixteenth = landed.position.whole_steps(sixteenths(1)?)?;
        let (bar, step) = (sixteenth / 16 + 1, sixteenth % 16 + 1);
        let held = landed
            .held_by
            .map_or("", |_| "  (held back by the lookahead)");
        println!(
            "{name}: asked at bar {}.{}, lands at bar {bar}.{step}{held}",
            at / 16 + 1,
            at % 16 + 1
        );
    }
    let until = sixteenths(16 * BARS)?;
    let end = tempo.frame_at(until)?.get() + 12_000;
    render_to(&mut live, end)?;

    let take = live.capture(until)?;
    let exported = export(&take, jam([0, 0]), until)?;
    let mut replay = Session::new(take, jam([0, 0]), Setup::default())?;
    render_to(&mut replay, end)?;
    let (live, replay) = (live.heard(), replay.heard());
    println!(
        "{} frames, identical on replay: {}",
        live.len(),
        live == replay
    );
    fs::write(folder.join("live.wav"), wav(&live)?)?;
    fs::write(folder.join("replay.wav"), wav(&replay)?)?;
    fs::write(folder.join("mix.wav"), wav(&exported.mix)?)?;
    for (name, stem) in ["kick", "bass"].iter().zip(&exported.stems) {
        fs::write(folder.join(format!("stem-{name}.wav")), wav(stem)?)?;
    }
    println!(
        "wrote live, replay, mix and stem files to {}",
        folder.display()
    );
    Ok(())
}
