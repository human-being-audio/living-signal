//! Addresses on a device's two-axis pad. These are choices of
//! controls. They carry neither sound nor spare copies of the values.

use crate::{Device, Id, Project, What, document::Unknown};

/// In order, the horizontal and vertical controls. None leaves that
/// axis unassigned. A plugin number never means a native knob.
pub type Axes = [Option<What>; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
}

impl Axis {
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
        }
    }
}

impl Device {
    /// A new device uses its first two continuous controls. A plugin
    /// has no assignment until the player chooses a setting.
    #[must_use]
    pub fn axes(&self) -> Axes {
        if let Some(axes) = self.xy.as_deref() {
            return axes.clone();
        }
        let mut knobs = self.parameters().iter().filter(|p| !p.is_switch());
        std::array::from_fn(|_| knobs.next().map(|p| What::from(p.key)))
    }

    #[must_use]
    pub fn can_assign_axes(&self) -> bool {
        !self.unknown.contains_key("xy") && self.has_version()
    }

    /// Keep unreadable fields in place. In particular, a future
    /// version of an axis must not silence the whole device.
    pub(crate) fn read_axes(unknown: &mut Unknown) -> Option<Box<Axes>> {
        let pair: Axes = crate::json::part(unknown.get("xy")?).ok()?;
        if pair[0].is_some() && pair[0] == pair[1] {
            return None;
        }
        unknown.remove("xy");
        Some(Box::new(pair))
    }
}

impl Project {
    pub(crate) fn assign(&mut self, part: Id, axis: Axis, target: Option<&What>) {
        let Some(device) = self.devices_mut().find(|d| d.id == part) else {
            return;
        };
        let valid = |what: &What| match what {
            What::Number(_) => device.is_plugin(),
            What::Name(key) => device.parameter(key).is_some_and(|p| !p.is_switch()),
        };
        if !device.can_assign_axes() || target.is_some_and(|t| !valid(t)) {
            return;
        }
        let mut pair = device.axes();
        let i = axis.index();
        if pair[i].as_ref() == target {
            return;
        }
        if target.is_some() && pair[1 - i].as_ref() == target {
            pair.swap(0, 1);
        } else {
            pair[i] = target.cloned();
        }
        device.xy = Some(Box::new(pair));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Edit, Settings};

    #[test]
    fn assignments_follow_the_device_and_never_change_the_sound() {
        let mut song = Project::default();
        let kick = Device::new("kick", Settings::new());
        let part = kick.id;
        let at_rest = kick.clone();
        song.apply(&Edit::AddTrack);
        song.tracks[0].devices.push(kick);
        song.apply(&Edit::AssignAxis {
            part,
            axis: Axis::Y,
            what: Some("decay".into()),
        });
        let text = song.to_text();
        let copy = Project::from_text(&text).unwrap();
        let after = copy.device(part).unwrap();
        assert_eq!(after.axes(), [Some("pitch".into()), Some("decay".into())]);
        assert_eq!(after.settings, Settings::new());
        assert!(at_rest.wired_like(after));
        song.apply(&Edit::AssignAxis {
            part,
            axis: Axis::X,
            what: Some("decay".into()),
        });
        assert_eq!(
            song.device(part).unwrap().axes(),
            [Some("decay".into()), Some("pitch".into())]
        );
        song.apply(&Edit::AssignAxis {
            part,
            axis: Axis::X,
            what: None,
        });
        let reopened = Project::from_text(&song.to_text()).unwrap();
        assert_eq!(
            reopened.device(part).unwrap().axes(),
            [None, Some("pitch".into())]
        );
    }

    #[test]
    fn an_unreadable_assignment_survives_without_hiding_a_device() {
        let mut song = Project::default();
        let mut device = Device::new("drive", Settings::new());
        let part = device.id;
        let future = serde_json::json!({"version":99});
        device.unknown.insert("xy".into(), future.clone());
        song.master.devices.push(device);
        let opened = Project::read(&song.to_text()).unwrap();
        let mut kept = opened.project;
        let device = kept.device(part).unwrap();
        assert!(!device.can_assign_axes());
        kept.apply(&Edit::AssignAxis {
            part,
            axis: Axis::X,
            what: Some("drive".into()),
        });
        let text = kept.to_text();
        let copy = Project::from_text(&text).unwrap();
        assert_eq!(copy.device(part).unwrap().unknown.get("xy"), Some(&future));
        assert_eq!(Project::read(&text).unwrap().mended, opened.mended);
        assert_eq!(opened.mended.len(), 1);
        assert!(opened.mended[0].contains("X/Y controls"));
    }
}
