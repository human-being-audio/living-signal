//! Keep the age of the one attack in each reading that can
//! already have begun when a captured pass starts.

use std::sync::Arc;
use timing::{OutOfRange, Quarters};

use super::{Ages, Cut, Follow, subtract};
use crate::{Phase, SoundWindow};

fn clock(
    follow: Option<&Follow>,
    window: Option<SoundWindow>,
    base: Quarters,
    on: Quarters,
) -> Result<Quarters, OutOfRange> {
    let Some(f) = follow.filter(|f| f.map.pitch().is_some()) else {
        return Ok(base);
    };
    let reverse = window.ok_or(OutOfRange)?.reverse;
    let zero = f.zero(base, reverse)?;
    Ok(base.min(f.interval(zero, reverse, on)?.origin))
}

/// An attack can even predate the beginning of its reading, for
/// example when that reading is the second half of a split.
pub(super) fn earliest(cut: &Cut, base: Quarters, on: Quarters) -> Result<Quarters, OutOfRange> {
    let first = clock(cut.follow.as_deref(), cut.window(), base, on)?;
    let Some(other) = &cut.crossfade else {
        return Ok(first);
    };
    let old = clock(
        other.follow.as_deref(),
        other.window,
        subtract(base, other.before)?,
        on,
    )?;
    Ok(first.min(old))
}

struct Seam {
    edge: Quarters,
    since: Quarters,
    on: Quarters,
}

impl Ages<'_> {
    pub(super) fn keep_attacks(
        &self,
        cut: &mut Cut,
        base: Quarters,
        on: Quarters,
        edge: Quarters,
        since: Quarters,
    ) -> Result<(), OutOfRange> {
        let seam = Seam { edge, since, on };
        let window = cut.window();
        self.keep_attack(&mut cut.follow, window, base, &seam)?;
        if let Some(old) = &mut cut.crossfade
            && old.follow.as_ref().is_some_and(|f| f.map.pitch().is_some())
        {
            let old = Arc::make_mut(old);
            self.keep_attack(
                &mut old.follow,
                old.window,
                subtract(base, old.before)?,
                &seam,
            )?;
        }
        Ok(())
    }

    fn keep_attack(
        &self,
        side: &mut Option<Arc<Follow>>,
        window: Option<SoundWindow>,
        base: Quarters,
        seam: &Seam,
    ) -> Result<(), OutOfRange> {
        let Some(f) = side else { return Ok(()) };
        if f.map.pitch().is_none() {
            return Ok(());
        }
        let reverse = window.ok_or(OutOfRange)?.reverse;
        let part = f.interval(f.zero(base, reverse)?, reverse, seam.on)?;
        if part.origin >= seam.edge {
            return Ok(());
        }
        let origin = self.origin(seam.edge, seam.since, part.origin)?;
        if origin != part.origin.minus(self.repeated)? {
            let shift = part.start.minus(self.repeated)?.minus(origin)?;
            let moved = (shift != Quarters::ZERO).then_some(Phase {
                frame: part.attack.first,
                shift,
            });
            Arc::make_mut(f).phase = moved;
        }
        Ok(())
    }
}
