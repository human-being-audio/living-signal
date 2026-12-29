use super::{Macro, Push};
use crate::{Id, Project, Within};

#[derive(Clone, Debug, PartialEq)]
pub enum MacroEdit {
    Add {
        rack: Id,
        name: String,
    },
    Name {
        source: Id,
        name: String,
    },
    Remove(Id),
    /// A new route, or new amounts on a route of the same id.
    Route {
        source: Id,
        push: Push,
    },
    Disconnect {
        source: Id,
        route: Id,
    },
}

impl MacroEdit {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Add { .. } => "Add macro",
            Self::Name { .. } => "Rename macro",
            Self::Remove(_) => "Delete macro",
            Self::Route { .. } => "Map macro",
            Self::Disconnect { .. } => "Remove mapping",
        }
    }
}

const MISSING: &str = "this macro is no longer here";

impl Project {
    fn macros_mut(&mut self, id: Id) -> Result<&mut Vec<Macro>, &'static str> {
        let (track, slot) = self.device_at(id).ok_or(MISSING)?;
        let device = &mut self.strip_mut(track).ok_or(MISSING)?.devices[slot];
        let rack = device.rack.as_mut().ok_or("choose a rack for this macro")?;
        Ok(&mut rack.macros)
    }

    fn find_macro(&self, source: Id) -> Result<(Id, usize), &'static str> {
        let Some((track, Within::Macro(slot, n))) = self.part_at(source) else {
            return Err(MISSING);
        };
        Ok((self.strip(track).ok_or(MISSING)?.devices[slot].id, n))
    }

    fn source_mut(&mut self, source: Id) -> Result<&mut Macro, &'static str> {
        let (device, n) = self.find_macro(source)?;
        Ok(&mut self.macros_mut(device)?[n])
    }

    pub(crate) fn edit_macro(&mut self, edit: &MacroEdit) -> Result<(), &'static str> {
        match edit {
            MacroEdit::Add { rack, name } => self.macros_mut(*rack)?.push(Macro::new(name)),
            MacroEdit::Name { source, name } => {
                let knob = self.source_mut(*source)?;
                let before = std::mem::replace(&mut knob.name, name.clone());
                if let Some(at) = self.lane_on(*source, crate::parameter::AMOUNT.key)
                    && self.controls[at].name == before
                {
                    self.controls[at].name.clone_from(name);
                }
            }
            MacroEdit::Remove(id) => {
                let (device, n) = self.find_macro(*id)?;
                self.macros_mut(device)?.remove(n);
                self.forget(&[*id]);
            }
            MacroEdit::Route { source, push } => {
                let routes = &mut self.source_mut(*source)?.routes;
                if let Some(old) = routes.iter_mut().find(|old| old.id == push.id) {
                    if old.part != push.part || old.what != push.what {
                        return Err("the destination of this mapping has changed");
                    }
                    old.low = push.low;
                    old.high = push.high;
                } else {
                    if self.destination(push).is_none() {
                        return Err("choose a built-in knob or a macro inside the rack");
                    }
                    self.source_mut(*source)?.routes.push(push.clone());
                }
            }
            MacroEdit::Disconnect { source, route } => {
                let routes = &mut self.source_mut(*source)?.routes;
                let pos = routes
                    .iter()
                    .position(|push| push.id == *route)
                    .ok_or("this mapping is no longer here")?;
                routes.remove(pos);
            }
        }
        Ok(())
    }

    pub(crate) fn forget_pushes(&mut self, gone: &[Id]) {
        if !gone.is_empty() && self.has_macros() {
            for rack in self.devices_mut().filter_map(|d| d.rack.as_mut()) {
                for knob in &mut rack.macros {
                    knob.routes.retain(|push| !gone.contains(&push.part));
                }
            }
        }
    }
}
