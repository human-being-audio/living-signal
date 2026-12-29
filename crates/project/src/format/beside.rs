//! What a file says that we don't recognize, for parts that are too small to carry it
//! themselves. It is written back with the part that it was found on, and goes with it.

use std::{borrow::Cow, collections::HashMap, sync::Arc};

use serde_json::Value;
use timing::Quarters;

use crate::{Control, Id, MeterChange, Step, TempoPoint, Trigger, document::Unknown};

/// An exact beat, as [`timing::Quarters::ratio`] has it.
pub(super) type Beat = (i128, i128);

/// Which part it was found on. Points are known by their beat and place
/// among the points there. An edit that changes either moves their fields too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Of {
    Loop,
    /// The mix of a track, or of the master.
    Mix(Id),
    Send(Id),
    Placement(Id),
    Rolls(Id),
    /// What a control turns.
    Turns(Id),
    /// What a device listens to.
    Input(Id),
    /// A point of a control, and how many were on that beat before it.
    Point(Id, Beat, usize),
    Tempo(Beat, usize),
    Bar(u32),
    /// What a scene does with a track.
    Slot(Id, Id),
    Pad(Trigger),
    /// What a pad does something to.
    Does(Trigger),
}

/// All of it. A copy costs nothing, and hardly any song has any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Beside(Option<Arc<Inside>>);

/// An input that we don't play. It need not name a track that we know. Only a source that
/// was a track here can be lost by deleting one. What it is for is among its fields.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum OtherInput {
    From {
        part: Id,
        was_track: bool,
        fields: Unknown,
    },
    /// It can't be read.
    Damaged(Value),
}

impl OtherInput {
    /// Whether it says that a ducker listens to it.
    pub(super) fn is_key(&self) -> bool {
        let into = match self {
            Self::From { fields, .. } => fields.get("into"),
            Self::Damaged(damaged) => damaged.get("into"),
        };
        into.and_then(Value::as_str) == Some(super::parts::KEY)
    }
}

/// What a device listens to beside the one that we play.
#[derive(Clone, Debug, Default, PartialEq)]
struct Inputs {
    /// The one that we would play, if it leads to nothing.
    lost: Option<OtherInput>,
    others: Vec<OtherInput>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Inside {
    fields: HashMap<Of, Unknown>,
    /// Inputs in file order, by device. Sources stay as ids so that moving
    /// a track cannot change what they mean.
    inputs: HashMap<Id, Inputs>,
    /// Lanes that turn nothing, in file order, with the place that each had in the list.
    lanes: Vec<(usize, Value)>,
    /// Cuts that we can't play, by their clip, with the place that each had in its list.
    cuts: HashMap<Id, Vec<(usize, Value)>>,
    // No position means the list itself was unreadable.
    maps: Vec<(Option<usize>, Value)>,
    banks: Vec<(Option<usize>, Value)>,
    comps: Vec<(Option<usize>, Value)>,
    /// Slots that do something that we can't, by their scene and their track.
    slots: HashMap<(Id, Id), Value>,
    /// Pads that do something that we can't, or to something that isn't there.
    pads: Vec<Value>,
    /// What the song says that it needs, as far as nobody can read it.
    needs: Option<Value>,
}

impl Beside {
    fn inside(&mut self) -> &mut Inside {
        Arc::make_mut(self.0.get_or_insert_default())
    }

    pub(super) fn keep(&mut self, of: Of, unknown: Unknown) {
        if !unknown.is_empty() {
            self.inside().fields.insert(of, unknown);
        }
    }

    /// The first tempo can usually be written as the speed alone. If it
    /// carries anything else it needs its own place in the list.
    pub(crate) fn has_first_tempo(&self) -> bool {
        let first = |of: &Of| matches!(of, Of::Tempo(at, _) if *at == Quarters::ZERO.ratio());
        self.0
            .as_ref()
            .is_some_and(|inside| inside.fields.keys().any(first))
    }

    /// Move or remove a point. An edit can reach its neighbors but cannot pass
    /// them. So the same points come before it at either end of the move.
    /// A lane has a control id. The tempo has none.
    pub(crate) fn change_point(
        &mut self,
        control: Option<Id>,
        earlier: &(impl DoubleEndedIterator<Item = Quarters> + Clone),
        from: Quarters,
        to: Option<Quarters>,
    ) {
        let Some(inside) = &self.0 else { return };
        if to == Some(from) {
            return;
        }
        let place = |beat: Quarters| {
            let before = earlier.clone().rev().take_while(|&at| at == beat);
            (beat.ratio(), before.count())
        };
        let from = place(from);
        let to = to.map(place);
        let key = |(at, n)| control.map_or(Of::Tempo(at, n), |id| Of::Point(id, at, n));
        let after = |of| {
            let (at, n) = match of {
                Of::Point(id, at, n) if control == Some(id) => (at, n),
                Of::Tempo(at, n) if control.is_none() => (at, n),
                _ => return Some(of),
            };
            if (at, n) == from {
                to.map(key)
            } else if at == from.0 && n > from.1 {
                Some(key((at, n - 1)))
            } else if to.is_some_and(|(beat, place)| at == beat && n >= place) {
                Some(key((at, n + 1)))
            } else {
                Some(of)
            }
        };
        // Lift all the affected fields before putting any back. One point
        // can be going to the place another is leaving.
        if inside.fields.keys().all(|&of| after(of) == Some(of)) {
            return;
        }
        let inside = self.inside();
        let mut moved = Vec::new();
        inside.fields.retain(|&of, fields| {
            let Some(new) = after(of) else { return false };
            if new == of {
                return true;
            }
            moved.push((new, std::mem::take(fields)));
            false
        });
        inside.fields.extend(moved);
        if *inside == Inside::default() {
            self.0 = None;
        }
    }

    /// A field belongs to the original point. A new tempo or bar
    /// that replaces it at the same position must not inherit it.
    pub(crate) fn captured_clock(
        &mut self,
        tempos: &[TempoPoint],
        after: &[TempoPoint],
        bars: &[MeterChange],
        written: &[MeterChange],
    ) {
        self.keep_matching(|of| match *of {
            Of::Tempo((top, bottom), n) => {
                let Some(at) = Quarters::from_ratio(top, bottom) else {
                    return false;
                };
                let point = |points: &[TempoPoint]| {
                    let first = points.partition_point(|p| p.at < at);
                    points
                        .get(first.checked_add(n)?)
                        .copied()
                        .filter(|p| p.at == at)
                };
                point(tempos).is_some_and(|p| point(after) == Some(p))
            }
            Of::Bar(bar) => {
                let meter = |bars: &[MeterChange]| {
                    let index = bars.binary_search_by_key(&bar, |b| b.bar).ok()?;
                    bars.get(index).copied()
                };
                meter(bars).is_some_and(|b| meter(written) == Some(b))
            }
            _ => true,
        });
    }

    /// Capture leaves the order of controls alone. A field follows a
    /// surviving value at the same place in a jump. Forget the others
    /// now, before a new point can use an old beat.
    pub(crate) fn captured(&mut self, original: &[Control], written: &[Control]) {
        let Some(inside) = &self.0 else { return };
        if !inside.fields.keys().any(|of| matches!(of, Of::Point(..))) {
            return;
        }
        let lanes: HashMap<_, _> = original
            .iter()
            .zip(written)
            .map(|(old, new)| (old.id, (&old.steps, &new.steps)))
            .collect();
        let keep = |of: &Of| {
            let Of::Point(id, (top, bottom), n) = *of else {
                return true;
            };
            let Some((old, new)) = lanes.get(&id) else {
                return false;
            };
            let Some(at) = Quarters::from_ratio(top, bottom) else {
                return false;
            };
            let bits = |lane: &[Step]| {
                let first = lane.partition_point(|step| step.at < at);
                let step = lane.get(first.checked_add(n)?)?;
                (step.at == at).then_some(step.value.to_bits())
            };
            bits(old).is_some_and(|value| bits(new) == Some(value))
        };
        self.keep_matching(keep);
    }

    /// Forget the old addresses once for all the lanes in this edit.
    pub(crate) fn clear_points(&mut self, lanes: &std::collections::HashSet<Id>) {
        self.keep_matching(|of| !matches!(of, Of::Point(id,..) if lanes.contains(id)));
    }

    /// A real point takes its own fields to its new place in a jump.
    /// An endpoint made by cutting a line has no fields to bring.
    pub(crate) fn carry_points(
        &mut self,
        id: Id,
        now: (&Self, &[Step]),
        copied: (&Self, &[Step]),
        points: &[crate::lane::interval::Point],
        budget: &mut crate::edit::expansion::Expansion,
    ) -> Result<(), timing::OutOfRange> {
        let (current, _) = now;
        let (original, _) = copied;
        if current.0.is_none() && original.0.is_none() {
            return Ok(());
        }
        let order = before(points.iter().map(|p| p.step.at.ratio()));
        for (point, n) in points.iter().zip(order) {
            let Some(i) = point.source else { continue };
            let (fields, steps) = if point.copied { copied } else { now };
            let Some(inside) = &fields.0 else { continue };
            let at = steps[i].at;
            let index = i - steps[..i].partition_point(|step| step.at < at);
            if let Some(extra) = inside.fields.get(&Of::Point(id, at.ratio(), index)) {
                budget.fields(extra)?;
                self.keep(Of::Point(id, point.step.at.ratio(), n), extra.clone());
            }
        }
        Ok(())
    }

    fn keep_matching(&mut self, keep: impl Fn(&Of) -> bool) {
        let Some(inside) = &self.0 else { return };
        if !inside.fields.keys().all(&keep) {
            let inside = self.inside();
            inside.fields.retain(|of, _| keep(of));
            if *inside == Inside::default() {
                self.0 = None;
            }
        }
    }

    pub(super) fn keep_inputs(
        &mut self,
        device: Id,
        lost: Option<OtherInput>,
        others: Vec<OtherInput>,
    ) {
        if lost.is_some() || !others.is_empty() {
            let inputs = Inputs { lost, others };
            self.inside().inputs.insert(device, inputs);
        }
    }

    /// The input that we would play if it leads to nothing, and all others.
    pub(super) fn inputs(&self, device: Id) -> (Option<&OtherInput>, &[OtherInput]) {
        let inside = self.0.as_ref();
        let found = inside.and_then(|inside| inside.inputs.get(&device));
        found.map_or((None, &[]), |inputs| (inputs.lost.as_ref(), &inputs.others))
    }

    /// Keep the original key ahead of any others. An explicit
    /// null port never supplies the track's ordinary output.
    pub(crate) fn silence_key(&mut self, device: Id, part: Id) {
        let inside = self.inside();
        let mut fields = inside.fields.remove(&Of::Input(device)).unwrap_or_default();
        fields.insert("into".into(), super::parts::KEY.into());
        fields.insert("port".into(), Value::Null);
        inside.inputs.entry(device).or_default().lost = Some(OtherInput::From {
            part,
            was_track: true,
            fields,
        });
    }

    /// Somebody has chosen what a device listens to, or that it is nothing.
    pub(crate) fn chosen_input(&mut self, device: Id) {
        if self.inputs(device).0.is_some()
            && let Some(inputs) = self.inside().inputs.get_mut(&device)
        {
            inputs.lost = None;
        }
    }

    pub(super) fn keep_lane(&mut self, place: usize, lane: Value) {
        self.inside().lanes.push((place, lane));
    }

    pub(super) fn lanes(&self) -> &[(usize, Value)] {
        self.0.as_ref().map_or(&[], |inside| &inside.lanes)
    }

    pub(super) fn keep_comp(&mut self, place: Option<usize>, comp: Value) {
        self.inside().comps.push((place, comp));
    }

    pub(super) fn comps(&self) -> &[(Option<usize>, Value)] {
        self.0.as_ref().map_or(&[], |inside| &inside.comps)
    }

    pub(super) fn keep_bank(&mut self, place: Option<usize>, bank: Value) {
        self.inside().banks.push((place, bank));
    }

    pub(super) fn banks(&self) -> &[(Option<usize>, Value)] {
        self.0.as_ref().map_or(&[], |inside| &inside.banks)
    }

    pub(super) fn kept_stretch(&self) -> bool {
        self.0.as_ref().is_some_and(|inside| {
            inside.maps.iter().any(|(_, map)| {
                map.get("stretch").is_some() || map.pointer("/unreadable/stretch").is_some()
            }) || inside.cuts.values().flatten().any(|(_, cut)| {
                cut.pointer("/reading/phase").is_some()
                    || cut.pointer("/join/reading/phase").is_some()
            })
        })
    }

    pub(super) fn kept_limit(&self) -> bool {
        self.0.as_ref().is_some_and(|inside| {
            inside.cuts.values().flatten().any(|(_, cut)| {
                cut.pointer("/reading/limit").is_some()
                    || cut.pointer("/join/reading/limit").is_some()
            })
        })
    }

    pub(super) fn keep_map(&mut self, place: Option<usize>, map: Value) {
        self.inside().maps.push((place, map));
    }

    pub(super) fn maps(&self) -> &[(Option<usize>, Value)] {
        self.0.as_ref().map_or(&[], |inside| &inside.maps)
    }

    /// A cut kept for repair can still need its clock, even when
    /// the last playable cut has stopped following it.
    pub(crate) fn kept_map_use(&self, id: Option<Id>) -> bool {
        let wanted = |value: &Value| id.is_none() || crate::json::part::<Id>(value).ok() == id;
        let follows = |cut: &Value| {
            cut.pointer("/reading/map").is_some_and(wanted)
                || cut.pointer("/join/reading/map").is_some_and(wanted)
        };
        self.0
            .as_ref()
            .is_some_and(|inside| inside.cuts.values().flatten().any(|(_, cut)| follows(cut)))
    }

    pub(super) fn keep_cut(&mut self, clip: Id, place: usize, cut: Value) {
        let cuts = self.inside().cuts.entry(clip).or_default();
        cuts.push((place, cut));
    }

    pub(super) fn cuts(&self, clip: Id) -> &[(usize, Value)] {
        let inside = self.0.as_ref();
        let found = inside.and_then(|inside| inside.cuts.get(&clip));
        found.map_or(&[], Vec::as_slice)
    }

    pub(super) fn keep_slot(&mut self, scene: Id, track: Id, does: Value) {
        self.inside().slots.insert((scene, track), does);
    }

    /// Only explicit replacement discards a kept action. Its extra fields
    /// describe that action, never a later occupant of the cell.
    pub(crate) fn forget_slot(&mut self, cell: (Id, Id)) {
        let key = Of::Slot(cell.0, cell.1);
        let Some(old) = &self.0 else { return };
        if old.slots.contains_key(&cell) || old.fields.contains_key(&key) {
            let inside = self.inside();
            inside.slots.remove(&cell);
            inside.fields.remove(&key);
            if *inside == Inside::default() {
                self.0 = None;
            }
        }
    }

    pub(crate) fn move_slot(&mut self, from: (Id, Id), to: (Id, Id)) {
        // A damaged reference may have left fields without an action.
        self.forget_slot(to);
        let old = Of::Slot(from.0, from.1);
        if self.0.as_ref().is_some_and(|i| i.fields.contains_key(&old)) {
            let fields = &mut self.inside().fields;
            if let Some(value) = fields.remove(&old) {
                fields.insert(Of::Slot(to.0, to.1), value);
            }
        }
    }

    pub(crate) fn forget_mapping(&mut self, trigger: Trigger) {
        self.keep_matching(|of| !matches!(*of, Of::Pad(key) | Of::Does(key) if key == trigger));
    }

    pub(super) fn keep_pad(&mut self, pad: Value) {
        self.inside().pads.push(pad);
    }

    /// Keep what is damaged of what a song needs. Returns how much that is.
    pub(super) fn keep_needs(&mut self, said: Option<Value>) -> usize {
        let (damaged, count) = match said {
            None => return 0,
            Some(Value::Array(mut all)) => {
                all.retain(|need| !need.is_string());
                let count = all.len();
                (Value::Array(all), count)
            }
            Some(damaged) => (damaged, 1),
        };
        if count > 0 {
            self.inside().needs = Some(damaged);
        }
        count
    }

    pub(super) fn needs(&self) -> Option<&Value> {
        self.0.as_ref()?.needs.as_ref()
    }

    pub(super) fn of(&self, of: Of) -> Cow<'_, Unknown> {
        let found = self.0.as_ref().and_then(|inside| inside.fields.get(&of));
        found.map_or_else(Cow::default, Cow::Borrowed)
    }

    pub(crate) fn slot(&self, scene: Id, track: Id) -> Option<&Value> {
        self.0.as_ref()?.slots.get(&(scene, track))
    }

    pub(super) fn pads(&self) -> &[Value] {
        self.0.as_ref().map_or(&[], |inside| &inside.pads)
    }
}

/// How many of the points before each one are on the same beat.
pub(super) fn before(beats: impl Iterator<Item = Beat>) -> impl Iterator<Item = usize> {
    let mut last = None;
    beats.map(move |at| {
        let count = match last {
            Some((beat, count)) if beat == at => count + 1,
            _ => 0,
        };
        last = Some((at, count));
        count
    })
}

impl Beside {
    pub(crate) fn fields_on_roll(&self, id: Id) -> bool {
        !self.of(Of::Rolls(id)).is_empty()
    }
}
