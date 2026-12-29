//! A point and the original of a line starting on it.

use super::super::parts::WrittenStep;
use super::{Beside, Id, Mends, Of, OrKept, before, owned};
use crate::Step;

/// What an editor reads must be in playback order. Keep the two sides of
/// a jump in file order, with their fields, before counting places on a beat.
pub(super) fn read_steps(
    beside: &mut Beside,
    mends: &mut Mends,
    id: Id,
    mut steps: Vec<WrittenStep<'_>>,
) -> Vec<Step> {
    steps.sort_by_key(|step| step.at);
    let counts: Vec<_> = before(steps.iter().map(|step| step.at.ratio())).collect();
    steps
        .into_iter()
        .zip(counts)
        .map(|(step, count)| {
            beside.keep(Of::Point(id, step.at.ratio(), count), owned(step.unknown));
            Step {
                at: step.at,
                value: step.value,
                line: step.line,
                source_line: match step.source_line {
                    Some(OrKept::Part(line)) => Some(std::sync::Arc::new(line.into())),
                    Some(OrKept::Kept(_)) => {
                        mends.add("part of an automation line".into());
                        None
                    }
                    None => None,
                },
            }
        })
        .collect()
}
