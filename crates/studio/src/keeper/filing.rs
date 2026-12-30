use super::{ErrorKind, Held, Id, KeptTake, Unwritten, Vault, Work, io};

impl Work {
    /// Every take that isn't in the record itself, each in a file that is there now.
    pub(super) fn write_takes(
        &mut self,
        vault: &Vault,
        has_own: Option<Id>,
    ) -> io::Result<Vec<KeptTake>> {
        for take in &self.takes.all.clone() {
            let id = take.label.id;
            if has_own == Some(id) {
                continue;
            }
            // Capture read a previously missing file. Stop copying the old
            // refusal into later recovery records, including after Undo.
            if matches!(take.held, Held::File(_))
                && take.label.refused.is_none()
                && self
                    .unwritable
                    .get(&id)
                    .is_some_and(|lost| lost.refused.is_some())
            {
                self.unwritable.remove(&id);
            }
            let is_whole = take.passes.all.is_empty() || !self.without_passes.contains(&id);
            if self.unwritable.contains_key(&id) || vault.has_take(id) && is_whole {
                continue;
            }
            let written = match &take.held {
                Held::Here(played) => played
                    .written(&take.label.tapes)
                    .map_err(|why| io::Error::new(ErrorKind::InvalidData, why))
                    .and_then(|(before, song)| {
                        let passes = &take.passes;
                        let on = passes.on.with_memories(&passes.memories);
                        vault.keep_passes(id, &before, &song, (&on, &passes.all))
                    }),
                Held::File(path) => {
                    let label = take.label.clone();
                    let path = path.clone();
                    vault.bring_take(&KeptTake { label, path }).map(|()| None)
                }
            };
            let is_here = matches!(take.held, Held::Here(_));
            // The newest finished take may still need Undo. Once a new
            // performance has something to keep, it gets its own record.
            let is_newest = self.playing.is_none()
                && self.takes.newest == Some(id)
                && take.label.captured.is_none();
            let is_hopeless = |error: &io::Error| match error.kind() {
                // Like one that failed, the newest leaves the copy that there is alone. An
                // older one must not be in the way of whatever has happened since.
                ErrorKind::InvalidData | ErrorKind::FileTooLarge => !(is_here && is_newest),
                // Its file is gone. For the others it is the folder that is.
                ErrorKind::NotFound => !is_here,
                _ => false,
            };
            match written {
                // It stays in the list, so that its recordings stay as well.
                Err(error) if is_hopeless(&error) => {
                    let lost =
                        Unwritten::new(vault, take, &error, self.checkpoints.get(&id).copied());
                    if !lost.same_file {
                        self.preserve();
                    }
                    self.unwritable.insert(id, lost);
                }
                // Another try would end like this one.
                written => self.only_take.extend(written?.map(|why| (id, why))),
            }
            if take.passes.all.is_empty() {
                self.without_passes.insert(id);
            } else {
                self.without_passes.remove(&id);
            }
        }
        let others = self.takes.all.iter().map(|take| &take.label);
        let others = others.filter(|label| has_own != Some(label.id));
        let named = others.map(|label| {
            let mut label = label.clone();
            // Nobody should be offered what isn't there.
            label.refused = self.unwritable.get(&label.id).and_then(|lost| lost.refused);
            if label.refused.is_some() || self.only_take.contains_key(&label.id) {
                label.passes.clear();
            }
            vault.kept_take(label)
        });
        Ok(named.collect())
    }
}
