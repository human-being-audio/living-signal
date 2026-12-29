//! What plugins say about their settings. All of it is written by strangers.

use std::{collections::HashMap, sync::Arc};

use studio::Setting;

/// The most letters of a name that are kept, and of what a value is called.
const LETTERS: usize = 80;

/// How many values are remembered with what they are called. When it is full, it
/// starts over.
const VALUES: usize = 8_192;

/// Text that can be shown on one line.
pub(crate) fn plain(text: &str) -> String {
    let letters = text.chars().map(|letter| match letter {
        letter if letter.is_whitespace() => ' ',
        letter => letter,
    });
    // Some turn the text around them, or are not there to be seen.
    let hidden = |letter: &char| {
        letter.is_control()
            || matches!(letter, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let letters: String = letters
        .filter(|letter| !hidden(letter))
        .take(LETTERS)
        .collect();
    letters.trim().to_owned()
}

/// The settings of a plugin, as far as they make sense.
pub(crate) fn settings(all: &[plugins::Setting]) -> Arc<[Setting]> {
    let is_real = |setting: &&plugins::Setting| {
        let numbers = [setting.least, setting.most, setting.usual];
        numbers.iter().all(|number| number.is_finite()) && setting.least < setting.most
    };
    let ours = |setting: &plugins::Setting| Setting {
        id: setting.id,
        name: plain(&setting.name),
        group: plain(&setting.group),
        steps: setting.steps,
        least: setting.least,
        most: setting.most,
        usual: setting.usual.clamp(setting.least, setting.most),
    };
    all.iter().filter(is_real).map(ours).collect()
}

/// What a plugin calls the values of its settings.
#[derive(Debug, Default)]
pub(crate) struct Spoken {
    /// By setting and value. `None` if it has been asked and hasn't said.
    values: HashMap<(u32, u64), Option<String>>,
    /// What each setting said last.
    last: HashMap<u32, String>,
}

impl Spoken {
    /// What a value is called, or else what the last one of that setting was. Also
    /// whether somebody has to ask, which is said only once.
    pub(crate) fn look_up(&mut self, setting: u32, value: f64) -> (Option<String>, bool) {
        let last = || self.last.get(&setting).cloned();
        let key = (setting, value.to_bits());
        if let Some(known) = self.values.get(&key) {
            return (known.clone().or_else(last), false);
        }
        let last = last();
        if self.values.len() >= VALUES {
            self.values.clear();
        }
        self.values.insert(key, None);
        (last, true)
    }

    /// It has said what a value is called, or that it doesn't know. An empty name is
    /// none. Without any it is asked again the next time.
    pub(crate) fn learn(&mut self, setting: u32, value: f64, words: Option<&str>) {
        let key = (setting, value.to_bits());
        match words.map(plain) {
            Some(words) => {
                self.values.insert(key, Some(words.clone()));
                self.last.insert(setting, words);
            }
            None => drop(self.values.remove(&key)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_plugin_says_fits_on_a_line() {
        assert_eq!(plain("  2.3\tkHz\n"), "2.3 kHz");
        assert_eq!(plain("Cut\u{202e}off\u{0}\u{7}"), "Cutoff");
        assert_eq!(plain("Größe 大"), "Größe 大");
        assert_eq!(plain(&"é".repeat(500)).chars().count(), LETTERS);
    }

    #[test]
    fn settings_that_make_no_sense_are_left_out() {
        let setting = |id, least, most, usual| plugins::Setting {
            id,
            name: "\nGain ".into(),
            group: "A/B".into(),
            steps: 3,
            least,
            most,
            usual,
            now: usual,
        };
        let all = [
            setting(1, 0.0, 2.0, 9.0),
            setting(2, 1.0, 1.0, 1.0),
            setting(3, 0.0, f64::INFINITY, 0.0),
            setting(4, 5.0, -5.0, 0.0),
        ];
        let kept = settings(&all);
        assert_eq!(kept.len(), 1);
        let kept = &kept[0];
        assert_eq!((kept.id, kept.name.as_str(), kept.usual), (1, "Gain", 2.0));
    }

    #[test]
    fn a_value_is_asked_for_once_and_the_last_one_stands_in_for_it() {
        let mut spoken = Spoken::default();
        assert_eq!(spoken.look_up(1, 0.5), (None, true));
        assert_eq!(spoken.look_up(1, 0.5), (None, false), "it is on its way");
        spoken.learn(1, 0.5, Some("50 %"));
        assert_eq!(spoken.look_up(1, 0.5), (Some("50 %".into()), false));
        assert_eq!(spoken.look_up(1, 0.6), (Some("50 %".into()), true));
        assert_eq!(spoken.look_up(2, 0.5), (None, true), "that is another one");
        // One that wasn't answered can be asked for again.
        spoken.learn(1, 0.6, None);
        assert_eq!(spoken.look_up(1, 0.6), (Some("50 %".into()), true));
        for n in 0..20_000 {
            spoken.look_up(3, f64::from(n));
        }
        assert!(spoken.values.len() <= VALUES);
        assert_eq!(spoken.look_up(1, 0.5), (Some("50 %".into()), true));
    }
}
