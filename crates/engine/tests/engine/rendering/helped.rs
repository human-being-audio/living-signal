//! Threads that help the one that asks for sound.

use std::sync::{Arc, Mutex};

use engine::{Engine, Inputs, Now, Outputs, Processor, compile};
use timing::{AcceptedPlan, Graph};

use super::start;
use crate::{
    compiling::ROOMY,
    support::{BUFFERS, Devices, Lag, node},
};

/// Takes a tenth of a millisecond, and remembers which threads it was done on.
struct Slow(Arc<Mutex<std::collections::HashSet<std::thread::ThreadId>>>);

impl Processor for Slow {
    fn process(&mut self, _: &Now, _: &Inputs<'_>, _: &mut Outputs<'_>) {
        let began = std::time::Instant::now();
        while began.elapsed().as_micros() < 100 {
            std::hint::spin_loop();
        }
        let mut threads = self.0.lock().expect("nobody panics");
        threads.insert(std::thread::current().id());
    }
}

#[test]
fn helpers_do_some_of_the_work() {
    let threads = Arc::default();
    let mut nodes = vec![node(&[], &[0]); 16];
    nodes.push(node(&(0..16).map(|n| (n, 0, 0)).collect::<Vec<_>>(), &[]));
    let graph = Graph { nodes };
    let plan = compile(&graph).unwrap();
    let plan = AcceptedPlan::check(graph, plan, ROOMY).unwrap();
    let slow = |_| Box::new(Slow(Arc::clone(&threads))) as Box<dyn Processor>;
    let mut devices: Devices = (0..16).map(slow).collect();
    devices.push(Box::new(Lag::new(&[])));
    let mut engine = crate::support::helped(plan, devices, &start(None), BUFFERS).unwrap();
    let began = std::time::Instant::now();
    while threads.lock().unwrap().len() < 2 {
        engine.render(64).unwrap();
        assert!(began.elapsed().as_secs() < 30, "nobody helps");
    }
}
