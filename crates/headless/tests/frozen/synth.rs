//! A plugin that isn't there in a test. This stands in for it, and turns everything that
//! it is told into sound: which key, how hard, which setting, on which frame and in which
//! order.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use headless::{Frame, Outside, Piece, Remote, Told};
use timing::Latency;

/// How many frames later its sound comes.
const LATE: u32 = 48;

/// How long it goes on for after the last thing that it was told.
const LONG: u16 = 1 << 13;

#[derive(Debug, Default)]
struct Synth(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    /// Everything that it was told so far, in one number.
    told: u64,
    /// How many frames more it goes on for.
    left: u16,
    held: Vec<Frame>,
    ready: HashMap<u32, Vec<Frame>>,
    tickets: u32,
}

/// Everything before counts in what comes out, so another order is another number.
fn fold(so_far: u64, number: u64) -> u64 {
    let mixed = (so_far ^ number).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    mixed ^ mixed >> 29
}

fn level(told: u64) -> f32 {
    let steps = u16::try_from(told >> 48).expect("16 bits");
    (f32::from(steps) - 32_768.0) / 131_072.0
}

impl Remote for Synth {
    fn latency(&self) -> Latency {
        Latency::new(LATE)
    }

    fn ask(&self, piece: &Piece, heard: &[Frame], told: &[Told]) -> Option<u32> {
        let mut now = self.0.lock().expect("nobody panics");
        if piece.starts_over {
            (now.told, now.left) = (0, 0);
            now.held = vec![[0.0; 2]; LATE as usize];
        }
        let mut told = told.iter().peekable();
        for (at, &[left, right]) in (0..).zip(heard) {
            while let Some(told) = told.next_if(|told| told.at == at) {
                let says = match told.what {
                    engine::What::NoteOn {
                        key,
                        velocity,
                        tuning,
                    } => {
                        let pitch = f64::from(key) + tuning.semitones();
                        [1, u64::from(velocity.get()), pitch.to_bits()]
                    }
                    engine::What::NoteOff { key, velocity } => {
                        [2, u64::from(velocity.get()), u64::from(key)]
                    }
                    engine::What::Set { setting, value } => {
                        [3, u64::from(setting), value.to_bits()]
                    }
                };
                now.told = says.into_iter().fold(now.told, fold);
                now.left = LONG;
            }
            let level = level(now.told) * f32::from(now.left) / f32::from(LONG);
            now.left = now.left.saturating_sub(1);
            now.held.push([left + level, right - level]);
        }
        let rest = now.held.split_off(heard.len());
        let said = std::mem::replace(&mut now.held, rest);
        now.tickets += 1;
        let ticket = now.tickets;
        now.ready.insert(ticket, said);
        Some(ticket)
    }

    fn answer(&self, ticket: u32, out: &mut [Frame], _: Duration) -> bool {
        let said = self.0.lock().expect("nobody panics").ready.remove(&ticket);
        out.copy_from_slice(&said.expect("it was asked for"));
        true
    }
}

/// A new one, with nothing played on it yet.
pub(crate) fn synth() -> Arc<Outside> {
    Arc::new(Outside::new(Arc::new(Synth::default()), 1 << 18))
}
