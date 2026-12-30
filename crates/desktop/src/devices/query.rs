//! Shared search for the small device chooser and the dock.
//! Names and makers are literal. Short fragments of invisible type words
//! would make "ec" match every effect, and "in" almost everything.
use studio::{Known, Listed};

pub(crate) struct DeviceQuery(Vec<String>);

/// Prefer the fewest type words, then the most matches in the device name.
/// Equal scores keep the order in which the catalog presented them.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Rank {
    types: usize,
    makers: usize,
}

impl DeviceQuery {
    pub(crate) fn of(typed: &str) -> Self {
        let mut words = typed.split_whitespace().map(str::to_lowercase).peekable();
        let mut terms = Vec::new();
        while let Some(mut word) = words.next() {
            if matches!(word.as_str(), "built" | "plug")
                && let Some(suffix) = words.next_if(|s| matches!(s.as_str(), "in" | "ins"))
            {
                word.push('-');
                word.push_str(&suffix);
            }
            terms.push(word);
        }
        Self(terms)
    }

    pub(crate) fn unsupported(&self) -> bool {
        self.0
            .iter()
            .any(|s| matches!(s.as_str(), "au" | "auv3" | "vst2" | "aax"))
    }

    pub(crate) fn native(&self, known: &Known) -> Option<Rank> {
        self.rank(known.name, "", known.instrument, None)
    }

    pub(crate) fn plugin(&self, plugin: &Listed) -> Option<Rank> {
        let maker = plugin.vendor.trim();
        self.rank(
            &plugin.name,
            if maker.is_empty() {
                "Unknown maker"
            } else {
                maker
            },
            plugin.is_instrument,
            Some(plugin.format.name()),
        )
    }

    fn rank(
        &self,
        name: &str,
        maker: &str,
        instrument: bool,
        format: Option<&str>,
    ) -> Option<Rank> {
        let mut rank = Rank::default();
        if self.0.is_empty() {
            return Some(rank);
        }
        let name = name.to_lowercase();
        let maker = maker.to_lowercase();
        for word in &self.0 {
            if literal(&name, word) {
                continue;
            }
            if literal(&maker, word) {
                rank.makers += 1;
                continue;
            }
            if !describes(word, instrument, format) {
                return None;
            }
            rank.types += 1;
        }
        Some(rank)
    }
}

fn literal(text: &str, term: &str) -> bool {
    text.contains(term)
        || match term {
            "built-in" => text.contains("built in"),
            "built-ins" => text.contains("built ins"),
            "plug-in" => text.contains("plug in"),
            "plug-ins" => text.contains("plug ins"),
            _ => false,
        }
}

fn describes(term: &str, instrument: bool, format: Option<&str>) -> bool {
    let fits = |word: &str| word == term || (term.len() >= 3 && word.starts_with(term));
    let role = if instrument {
        fits("instruments")
    } else {
        fits("audio") || fits("effects") || fits("fx")
    };
    role || match format {
        Some(name) => {
            fits("plugins")
                || fits("plug-ins")
                || name.eq_ignore_ascii_case(term)
                || (term == "vst" && name == "VST3")
        }
        None => fits("built-ins") || fits("builtins") || fits("native"),
    }
}

/// Collapse vendor whitespace for comparison and display only. Loading
/// always uses the original format and installation ID.
pub(crate) fn clean_maker(vendor: &str) -> String {
    vendor.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn maker_label(vendor: &str) -> String {
    match vendor.to_lowercase().as_str() {
        "" => "Unknown maker".to_owned(),
        "built-in" | "unknown maker" => format!("Plugins by {vendor}"),
        _ => vendor.to_owned(),
    }
}

/// The words that somebody looks for, in small letters.
pub(crate) struct Search(Vec<String>);

impl Search {
    pub(crate) fn of(typed: &str) -> Self {
        let words = typed.split_whitespace();
        Self(words.map(str::to_lowercase).collect())
    }

    /// Whether every word is somewhere in these.
    pub(crate) fn fits(&self, parts: &[&str]) -> bool {
        // This is asked for thousands of plugins each time the list is drawn.
        self.0.is_empty() || {
            let whole = parts.join(" ").to_lowercase();
            self.0.iter().all(|word| whole.contains(word.as_str()))
        }
    }
}
