//! Names, and the field in which one is changed.

use project::{Edit, Named};
use rune::{El, Key, KeyEvent, TextEdit, Tx, text_input};
use studio::Command;

use crate::{
    Window,
    theme::{self, Theme},
};

const FIELD: &str = "name";

/// The name that is being changed, if there is one.
#[derive(Default)]
pub(crate) struct Naming {
    what: Option<Named>,
    edit: TextEdit,
    /// The field has had the focus, so losing it means being done.
    begun: bool,
}

impl Naming {
    /// Whether letters go into a name.
    pub(crate) const fn is_on(&self) -> bool {
        self.what.is_some()
    }

    /// What has a name can be somewhere else now, or gone.
    pub(crate) fn follow(&mut self, moved: impl FnOnce(Named) -> Option<Named>) {
        if let Some(what) = self.what {
            match moved(what) {
                None => *self = Self::default(),
                now => self.what = now,
            }
        }
    }
}

impl Window {
    fn named(&self, what: Named) -> Option<&str> {
        let project = self.studio.project();
        let name = match what {
            Named::Track(track) => &project.tracks.get(track)?.name,
            Named::Scene(row) => &project.scenes.get(row)?.name,
            Named::Clip(clip) => &project.clips.get(clip)?.name,
        };
        Some(name)
    }

    /// Start to change a name. All of it is selected, so typing replaces it.
    pub(crate) fn name(&mut self, what: Named, tx: &mut Tx) {
        self.finish_naming();
        let Some(name) = self.named(what) else { return };
        let mut edit = TextEdit::new(name);
        edit.anchor = 0;
        self.naming = Naming {
            what: Some(what),
            edit,
            begun: false,
        };
        tx.focus(FIELD, false);
    }

    pub(crate) fn finish_naming(&mut self) {
        let Naming { what, edit, .. } = std::mem::take(&mut self.naming);
        if let Some(what) = what.filter(|&what| self.named(what) != Some(&edit.text)) {
            let name = edit.text.clone();
            self.act(Command::Edit(Edit::Name { what, name }));
        }
    }

    /// Pressing anywhere else keeps what has been typed.
    pub(crate) fn tidy_naming(&mut self) {
        let naming = &mut self.naming;
        if naming.edit.focused {
            naming.begun = true;
        } else if naming.is_on() && naming.begun {
            self.finish_naming();
        }
    }
}

/// The field, if it is the name of this that is being changed.
pub(crate) fn field(window: &Window, what: Named, width: f32, theme: &Theme) -> Option<El> {
    if window.naming.what != Some(what) {
        return None;
    }
    let field = text_input(&window.naming.edit, theme::label())
        .key(FIELD)
        .label("Name")
        .single_line()
        .w(width)
        .h(24.0)
        .px(7.0)
        .fill(theme.ground)
        .border(1.0, theme.text)
        .color(theme.text)
        .on_edit(|window: &mut Window| &mut window.naming.edit)
        .on_submit(|window: &mut Window, tx| {
            window.finish_naming();
            tx.blur();
        })
        .on_input_key(|window: &mut Window, key: &KeyEvent, tx| {
            if key.key != Key::Escape {
                return false;
            }
            window.naming = Naming::default();
            tx.blur();
            true
        });
    Some(field)
}
