//! A running instance owns the news about its settings. A new
//! assignment keeps the device number but gets its own instance.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
};

use studio::Heard;

#[derive(Clone, Debug, Default)]
pub(crate) struct Source {
    retired: Arc<AtomicBool>,
}

pub(crate) struct Notice {
    source: Source,
    news: Heard,
}

impl Source {
    pub(crate) fn notice(&self, news: Heard) -> Notice {
        Notice {
            source: self.clone(),
            news,
        }
    }

    pub(crate) fn current(&self) -> bool {
        !self.retired.load(Relaxed)
    }

    pub(crate) fn retire(&self) {
        self.retired.store(true, Relaxed);
    }
}

impl Notice {
    pub(crate) fn saved_by(&self, source: &Source, number: u64) -> Option<project::Memory> {
        if let Heard::Remembers(id, memory) = &self.news
            && *id == number
            && Arc::ptr_eq(&self.source.retired, &source.retired)
        {
            return Some(memory.clone());
        }
        None
    }

    pub(crate) fn read(self) -> Option<Heard> {
        self.source.current().then_some(self.news)
    }
}

pub(crate) fn patch(wants: &project::Patch) -> plugins::Patch {
    let socket = |port: &project::Port| plugins::Socket {
        number: port.number,
        name: port.name.clone(),
        channels: port.channels,
        auxiliary: port.auxiliary,
    };
    plugins::Patch {
        inputs: wants.inputs.iter().map(socket).collect(),
        outputs: wants.outputs.iter().map(socket).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_final_save_cannot_undo_a_newer_edit_on_the_same_number() {
        let first = Source::default();
        let next = Source::default();
        let memory = |n| Heard::Remembers(4, project::Memory::of(&[n]));
        let before = first.notice(memory(1));
        first.retire();
        let new = next.notice(memory(2));
        let final_save = first.notice(memory(3));
        assert_eq!(before.read(), None);
        assert_eq!(new.read(), Some(memory(2)));
        assert_eq!(final_save.read(), None);
    }
}
