//! What a screen reader calls each track and scene. The written names and
//! the ids that keep focus and dispatch commands stay as they are.

use std::collections::{HashMap, HashSet};

use project::Project;
use studio::Studio;

use super::title;

pub(crate) struct Labels {
    pub(crate) tracks: Vec<String>,
    pub(crate) scenes: Vec<String>,
    pub(crate) controls: Vec<String>,
    pub(crate) faders: crate::mixer::Faders,
    pub(crate) by_track: Vec<Vec<usize>>,
    repeated: HashSet<(usize, usize)>,
    numbered: HashSet<(usize, usize)>,
    placement_tags: HashMap<usize, String>,
    number_sends: bool,
}

impl Labels {
    /// Rename and Delete share a vocabulary across tracks and scenes. If a
    /// generated name is itself a title, number that title too. Each suffix
    /// belongs to just one part, and each part is numbered at most once.
    pub(crate) fn of(studio: &Studio) -> Self {
        let project = studio.project();
        let count = project.tracks.len();
        let tracks = project.tracks.iter().map(|track| track.name.as_str());
        let scenes = project.scenes.iter().map(|scene| scene.name.as_str());
        let mut titles = HashMap::new();
        let mut pending = vec![];
        let mut labels = vec![];
        for (index, name) in tracks.chain(scenes).enumerate() {
            if let Some(other) = titles.insert(name, index) {
                pending.extend([other, index]);
            }
            if index < count
                && (name.ends_with(", automated")
                    || matches!(
                        name,
                        "Mix" | "all" | "All" | "export" | "Nothing" | "New group"
                    ))
            {
                pending.push(index);
            }
            labels.push(name.to_owned());
        }
        while let Some(index) = pending.pop() {
            let (name, kind, number) = if index < count {
                (&project.tracks[index].name, "track", index + 1)
            } else {
                let row = index - count;
                (&project.scenes[row].name, "scene", row + 1)
            };
            if labels[index] != *name {
                continue;
            }
            let label = format!("{name} ({kind} {number})");
            if let Some(&other) = titles.get(label.as_str()) {
                pending.push(other);
            }
            labels[index] = label;
        }
        let scenes = labels.split_off(count);
        let mut seen = HashMap::new();
        let mut repeated = HashSet::new();
        let comma = labels.iter().any(|name| name.contains(", "));
        let placement_tags = if comma {
            placement_tags(&labels)
        } else {
            HashMap::new()
        };
        let mut check_slots = comma;
        for (row, scene) in project.scenes.iter().enumerate() {
            for track in 0..scene.slots.len().min(count) {
                let name = title(studio, track, row);
                check_slots |= name.contains(" in ");
                if !name.is_empty()
                    && let Some(other) = seen.insert((track, name), row)
                {
                    repeated.extend([(track, other), (track, row)]);
                }
            }
        }
        let (controls, by_track) = controls(project, &labels);
        let mut result = Self {
            controls,
            by_track,
            faders: crate::mixer::Faders::of(project),
            placement_tags,
            number_sends: labels
                .iter()
                .any(|name| name.split_whitespace().any(|s| s == "to")),
            tracks: labels,
            scenes,
            repeated,
            numbered: HashSet::new(),
        };
        if check_slots {
            result.separate_slots(studio);
        }
        result
    }

    /// Even “A to B” can send to “C” while “A” sends to “B to C”.
    pub(crate) fn send(&self, from: usize, to: usize) -> String {
        let name = format!("{} to {}", self.tracks[from], self.tracks[to]);
        if self.number_sends {
            format!("{name} (tracks {} and {})", from + 1, to + 1)
        } else {
            name
        }
    }

    pub(crate) fn placement_tag(&self, track: usize) -> &str {
        self.placement_tags.get(&track).map_or("", String::as_str)
    }

    /// A literal title can include the separator between two names.
    /// Only build the complete list when such a title exists.
    fn separate_slots(&mut self, studio: &Studio) {
        let mut seen = HashMap::new();
        let mut pending = Vec::new();
        for (row, scene) in studio.project().scenes.iter().enumerate() {
            for track in 0..scene.slots.len().min(self.tracks.len()) {
                let name = title(studio, track, row);
                if name.is_empty() {
                    continue;
                }
                let label = self.brief(track, row, name);
                if let Some(other) = seen.insert(label, (track, row)) {
                    pending.extend([other, (track, row)]);
                }
            }
        }
        // Even a title that already ends with a track and scene number
        // cannot mask another slot. The final pair is unique.
        while let Some((track, row)) = pending.pop() {
            if self.numbered.insert((track, row)) {
                let label = self.slot(track, row, title(studio, track, row));
                if let Some(&other) = seen.get(&label) {
                    pending.push(other);
                }
            }
        }
    }

    pub(super) fn slot(&self, track: usize, scene: usize, clip: &str) -> String {
        let name = self.brief(track, scene, clip);
        if self.numbered.contains(&(track, scene)) {
            format!("{name} (track {}, scene {})", track + 1, scene + 1)
        } else {
            name
        }
    }

    fn brief(&self, track: usize, scene: usize, clip: &str) -> String {
        let called = &self.tracks[track];
        if self.repeated.contains(&(track, scene)) {
            format!("{called}, {clip} in {}", self.scenes[scene])
        } else {
            format!("{called}, {clip}")
        }
    }
}

/// Reserve the literal names before numbering repeats. Build the mixer
/// rows here too, so drawing a knob never scans other tracks or controls.
fn controls(project: &Project, tracks: &[String]) -> (Vec<String>, Vec<Vec<usize>>) {
    let mut by_track = vec![Vec::new(); tracks.len() + 1];
    let mut names = Vec::with_capacity(project.controls.len());
    let places = project.parts_at();
    for (index, control) in project.controls.iter().enumerate() {
        let track = places.get(&control.turns.part).map(|&(track, _)| track);
        if let Some(row) = track.and_then(|track| by_track.get_mut(track)) {
            row.push(index);
        }
        let whose = track.and_then(|track| tracks.get(track));
        let whose = whose.map_or("Mix", String::as_str);
        names.push(format!("{whose}, {}", control.name));
    }

    let mut next = HashMap::new();
    let mut changed = Vec::new();
    for (index, name) in names.iter().enumerate() {
        if next.insert(name, 2).is_some() {
            changed.push(index);
        }
    }
    // Every check advances the number for this name. Two different
    // names cannot produce the same label ending in a space and number.
    let mut numbered = Vec::new();
    for index in changed {
        let base = &names[index];
        let Some(mut number) = next.get(base).copied() else {
            continue;
        };
        loop {
            let label = format!("{base} {number}");
            number += 1;
            if !next.contains_key(&label) {
                numbered.push((index, label));
                break;
            }
        }
        next.insert(base, number);
    }
    for (index, label) in numbered {
        names[index] = label;
    }
    (names, by_track)
}

/// A placement starts with the track title and a comma. If that
/// prefix can also begin another track's label, give both a number.
/// Check the titles once, without walking every placement at redraw.
fn placement_tags(tracks: &[String]) -> HashMap<usize, String> {
    let mut tags = HashMap::new();
    let mut names: Vec<_> = tracks
        .iter()
        .enumerate()
        .map(|(i, title)| (format!("{title}, "), i))
        .collect();
    names.sort_unstable();
    let mut left = names.as_slice();
    while let Some(((prefix, _), rest)) = left.split_first() {
        // All names with this prefix are adjacent in sorted order.
        let more = rest
            .iter()
            .take_while(|(name, _)| name.starts_with(prefix.as_str()))
            .count();
        if more > 0 {
            for &(_, index) in &left[..=more] {
                tags.insert(index, format!(" (track {})", index + 1));
            }
        }
        left = &rest[more..];
    }
    tags
}
