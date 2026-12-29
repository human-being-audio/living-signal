//! Clip names, with a link and a count when they fit.

use std::{borrow::Cow, collections::HashMap};

use project::{Clip, Exact, Reading};
use rune::{El, text};

use crate::{
    shape,
    theme::{self, Theme},
};

pub(super) struct Caption {
    pub(super) words: El,
    pub(super) count: Option<[El; 2]>,
    pub(super) help: Cow<'static, str>,
}

/// Placements with the same count share its drawing for this view.
/// Each gets its own position. Names and screen-reader labels stay separate.
pub(super) struct Captions<'a> {
    theme: &'a Theme,
    link: El,
    counts: HashMap<usize, El>,
}

impl<'a> Captions<'a> {
    pub(super) fn new(theme: &'a Theme) -> Self {
        Self {
            theme,
            link: shape::link(theme.text),
            counts: HashMap::new(),
        }
    }

    pub(super) fn of(
        &mut self,
        clip: &Clip,
        (uses, lost): (usize, Option<String>),
        width: f32,
    ) -> Caption {
        let readings = || clip.sounds.iter().map(|cut| &cut.reading);
        let under = clip.sounds.iter().filter_map(|cut| cut.crossfade.as_ref());
        let reversed = readings()
            .chain(under.map(|join| &join.reading))
            .any(|reading| reading.backwards);
        let has_fade =
            |reading: &Reading| reading.fade_in > Exact::ZERO || reading.fade_out > Exact::ZERO;
        let fades = readings().any(has_fade);
        let joined = clip.sounds.iter().any(|cut| cut.crossfade.is_some());
        let arrow = if reversed { "← " } else { "" };
        let mark = if joined { "× " } else { "" };
        let speed = crate::sound_edits::speed_label(clip);
        let gain = crate::sound_edits::gain_label(clip);
        let words = if speed.is_some() || gain.is_some() || lost.is_some() {
            let mut line = format!("{mark}{arrow}{}", clip.name);
            for value in speed.iter().chain(&gain).chain(&lost) {
                line.push_str(" · ");
                line.push_str(value);
            }
            text(line)
        } else if joined || reversed {
            text(format!("{mark}{arrow}{}", clip.name))
        } else {
            text(clip.name.as_str())
        };
        let (space, count) = self.count(uses, width);
        let words = words
            .absolute(5.0, 2.0)
            .font(theme::small())
            .color(self.theme.text)
            .truncate()
            .w((width - 8.0 - space).max(0.0));
        let words = if count.is_some() {
            words.a11y_hidden()
        } else {
            words
        };
        let help = match (joined, reversed, fades) {
            (true, true, _) => "Crossfade with reversed sound. ",
            (true, false, _) => "Crossfade. ",
            (false, true, true) => "Reversed sound with fades. ",
            (false, true, false) => "Reversed sound. ",
            (false, false, true) => "Sound with fades. ",
            (false, false, false) => "",
        };
        let help = match speed {
            None => Cow::Borrowed(help),
            Some(value) if value == "Follows beat" => {
                Cow::Owned(format!("{help}Follows the beat. "))
            }
            Some(value) => Cow::Owned(format!("{help}Speed {value}. ")),
        };
        let help = match gain {
            None => help,
            Some(value) => Cow::Owned(format!("{help}Gain {value}. ")),
        };
        let help = match lost {
            None => help,
            Some(value) => Cow::Owned(format!("{help}{value}. ")),
        };
        Caption { words, count, help }
    }

    fn count(&mut self, uses: usize, width: f32) -> (f32, Option<[El; 2]>) {
        if uses < 2 || width < 76.0 {
            return (0.0, None);
        }
        let space = match uses {
            2..=9 => 28.0,
            10..=99 => 35.0,
            100..=999 => 42.0,
            _ => 51.0,
        };
        // Keep the icon on its own pixel boundary at fractional display scales.
        let count = self.counts.entry(uses.min(1_000)).or_insert_with(|| {
            let value = if uses > 999 {
                "999+".into()
            } else {
                uses.to_string()
            };
            text(value)
                .font(theme::small())
                .color(self.theme.text)
                .truncate()
                .w(space - 19.0)
                .a11y_hidden()
        });
        let x = width - space;
        let icon = self.link.clone().absolute(x, 4.0);
        let number = count.clone().absolute(x + 16.0, 2.0);
        (space, Some([icon, number]))
    }
}
