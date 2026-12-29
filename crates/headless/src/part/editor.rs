use super::{Entries, NodeId};

impl Entries {
    pub(crate) fn editor(&self, node: NodeId, setting: u32) -> Option<u64> {
        self.controls.iter().find_map(|(&id, places)| {
            places
                .iter()
                .any(|e| e.node == node && e.setting == setting)
                .then_some(id)
        })
    }
}
