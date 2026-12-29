//! A computer whose outputs go at speeds of their own, and don't all start.

use studio::{
    AudioHealth, Buffer, Destination, Input, Listener, Output, Rehearsal, Show, Sounds, Venue,
};

pub(crate) struct Computer {
    pub(crate) room: Rehearsal,
    rate: u32,
}

impl Computer {
    /// It goes at 44.1 kHz. All others go at 48.
    pub(crate) const SLOW: &str = "Slow";
    /// Somebody else is using it.
    pub(crate) const BROKEN: &str = "Broken";

    pub(crate) fn new(mut outputs: Vec<Output>) -> Self {
        let room = Rehearsal::default();
        outputs.extend([Self::SLOW, Self::BROKEN].map(|name| Output {
            id: name.into(),
            name: name.into(),
            channels: 2,
            is_system: false,
        }));
        room.has_outputs(outputs);
        Self { room, rate: 48_000 }
    }
}

impl Venue for Computer {
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn buffer(&self) -> Buffer {
        self.room.buffer()
    }
    fn set_buffer(&mut self, buffer: Buffer) {
        self.room.set_buffer(buffer);
    }
    fn audio_health(&self) -> AudioHealth {
        self.room.audio_health()
    }
    fn outputs(&self) -> Vec<Output> {
        self.room.outputs()
    }
    fn output(&self) -> Destination {
        self.room.output()
    }
    fn set_output(&mut self, output: Destination) {
        self.room.set_output(output);
    }
    fn goes_to(&self) -> Destination {
        self.room.goes_to()
    }
    fn look_again(&mut self) {
        self.room.look_again();
        self.rate = if self.goes_to().name() == Self::SLOW {
            44_100
        } else {
            48_000
        };
    }
    fn inputs(&self) -> Vec<Input> {
        self.room.inputs()
    }
    fn listen(&mut self, input: &str) -> Listener {
        self.room.listen(input)
    }
    fn begin(&mut self, mut show: Show, sounds: Sounds) {
        if self.goes_to().name() == Self::BROKEN {
            show.fail("It is in use".into());
        } else {
            self.room.begin(show, sounds);
        }
    }
}
