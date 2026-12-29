use std::{
    io::{self, Read, Write},
    path::PathBuf,
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// The longest message without what a plugin remembers.
const WORDS: u32 = 1 << 24;

/// The most that a plugin may remember of itself. Samplers write a lot.
const STATE: u32 = 1 << 28;

/// What we tell a plugin's process. Bytes can come with it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Order {
    /// Say what plugins a file has, without starting any.
    Scan {
        path: PathBuf,
    },
    /// Start one. The bytes are what it remembered, if there are any.
    /// Additional pairs change the stride of every shared audio
    /// slot. Reject either mismatch before opening the memory.
    #[serde(rename = "LoadV4")]
    Load {
        path: PathBuf,
        id: String,
        /// The name of the memory for its sound.
        memory: String,
        rate: u32,
        /// Take as long as it needs, because nobody is listening.
        offline: bool,
        patch: crate::Patch,
    },
    /// Say everything that it wants to remember.
    Save,
    /// Go back to what it remembered: the bytes.
    Restore,
    /// Show what it draws, in a window of this name, or bring that to the front.
    Show {
        title: String,
    },
    /// Read these settings out, by their numbers: where each is now, or what a value
    /// would be.
    Read(Vec<(u32, Option<f64>)>),
    /// Say which value of a setting somebody means who has typed this.
    Understand(u32, String),
    Quit,
}

/// What a plugin's process tells us.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Report {
    Found(Vec<Found>),
    Ready(Box<About>),
    /// The bytes are what it wants to remember.
    Saved,
    Restored,
    Shown,
    /// One for each that was asked for. `None` if it has none like that.
    Read(Vec<Option<Reading>>),
    /// `None` if it makes no sense to the plugin.
    Understood(Option<f64>),
    /// It couldn't do what it was told to.
    Failed {
        why: String,
    },
    /// An incompatible change or a failed start. No audio or
    /// further answers can follow this report.
    Stopped {
        why: String,
    },
    /// Replaces the list offered to the user, including automation permissions.
    Settings(Vec<Setting>),
    /// It has something new to remember.
    Changed,
    /// Somebody has turned this setting in its window.
    Touched(u32),
    /// It has started again, and is this many frames late from now on.
    Latency(u32),
    /// Its window had the focus, and it had no use for this key.
    Pressed(Press),
    /// Somebody has closed its window.
    Closed,
}

impl Report {
    /// Whether nobody has asked for it.
    pub(crate) const fn is_news(&self) -> bool {
        matches!(
            self,
            Self::Settings(_)
                | Self::Changed
                | Self::Touched(_)
                | Self::Latency(_)
                | Self::Pressed(_)
                | Self::Closed
        )
    }
}

/// A key that somebody has pressed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Press {
    /// What is on it.
    pub text: String,
    pub command: bool,
    pub shift: bool,
}

/// A plugin in a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    /// It stays the same on every computer.
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    /// It makes sound from notes.
    pub is_instrument: bool,
}

/// A plugin that has been started.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct About {
    pub panel: crate::Panel,
    pub found: Found,
    pub latency: u32,
    /// It can be shown.
    pub has_editor: bool,
    pub settings: Vec<Setting>,
}

/// A value of a setting, and what the plugin calls it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub value: f64,
    /// Such as `2.3 kHz`. Empty if it doesn't say.
    pub words: String,
}

/// Something about a plugin that can be turned, also by a song.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setting {
    /// The plugin's own number for it.
    pub id: u32,
    pub name: String,
    /// What it belongs to, with a slash between a group and one in it. Empty if it
    /// doesn't say.
    pub group: String,
    /// How many steps it goes in, or 0 if it is smooth.
    pub steps: u32,
    pub least: f64,
    pub most: f64,
    pub usual: f64,
    pub now: f64,
}

/// Say something, with some bytes.
///
/// # Errors
/// Nobody is there any more, or it is too much.
pub fn send(to: &mut impl Write, words: &impl Serialize, bytes: &[u8]) -> io::Result<()> {
    let words = serde_json::to_vec(words)?;
    let length = |part: &[u8], most: u32| {
        let length = u32::try_from(part.len()).ok();
        let length = length.filter(|&length| length <= most);
        length.ok_or_else(|| io::Error::other("that is too much to say at once"))
    };
    let word_count = length(&words, WORDS)?;
    let byte_count = length(bytes, STATE)?;
    to.write_all(&word_count.to_le_bytes())?;
    to.write_all(&byte_count.to_le_bytes())?;
    to.write_all(&words)?;
    to.write_all(bytes)?;
    to.flush()
}

/// Wait for the other side to say something.
///
/// # Errors
/// Nobody is there any more, or it makes no sense.
pub fn receive<T: DeserializeOwned>(from: &mut impl Read) -> io::Result<(T, Vec<u8>)> {
    let mut length = |most: u32| {
        let mut length = [0; 4];
        from.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length);
        if length > most {
            return Err(io::Error::other("nobody says that much at once"));
        }
        Ok(length)
    };
    let (words, bytes) = (length(WORDS)?, length(STATE)?);
    // It is only made room for as it comes.
    let mut read = |length: u32| {
        let mut part = vec![];
        let came = from.by_ref().take(length.into()).read_to_end(&mut part)?;
        if came == length as usize {
            Ok(part)
        } else {
            Err(io::Error::from(io::ErrorKind::UnexpectedEof))
        }
    };
    let (words, bytes) = (read(words)?, read(bytes)?);
    Ok((serde_json::from_slice(&words)?, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mismatched_workers_refuse_the_load_before_opening_shared_memory() {
        #[derive(Debug, Serialize, Deserialize)]
        enum Old {
            #[serde(rename = "LoadV3", alias = "LoadV2")]
            Load(serde_json::Value),
        }
        let old = Old::Load(serde_json::json!({
            "path": "synth", "id": "one", "memory": "/slot", "rate": 48000, "offline": false
        }));
        let new = Order::Load {
            path: "synth".into(),
            id: "one".into(),
            memory: "/slot".into(),
            rate: 48_000,
            offline: false,
            patch: crate::Patch::default(),
        };
        let mut previous = vec![];
        send(&mut previous, &old, &[]).unwrap();
        receive::<Order>(&mut &previous[..]).unwrap_err();
        let mut current = vec![];
        send(&mut current, &new, &[]).unwrap();
        receive::<Old>(&mut &current[..]).unwrap_err();
        assert_eq!(receive::<Order>(&mut &current[..]).unwrap().0, new);
    }

    #[test]
    fn what_is_said_arrives_with_its_bytes() {
        let mut line = vec![];
        send(&mut line, &Order::Restore, &[1, 2, 0, 255]).unwrap();
        send(&mut line, &Report::Latency(7), &[]).unwrap();
        let mut line = &line[..];
        assert_eq!(
            receive(&mut line).unwrap(),
            (Order::Restore, vec![1, 2, 0, 255])
        );
        assert_eq!(receive(&mut line).unwrap(), (Report::Latency(7), vec![]));
        let end = receive::<Report>(&mut line).unwrap_err();
        assert_eq!(end.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn a_setting_keeps_every_bit_between_the_host_and_the_worker() {
        let value = 12.0_f64 / 127.0;
        let order = Order::Read(vec![(42, Some(value))]);
        let report = Report::Understood(Some(value));
        let mut line = vec![];
        send(&mut line, &order, &[]).unwrap();
        send(&mut line, &report, &[]).unwrap();
        let mut line = &line[..];
        assert_eq!(receive::<Order>(&mut line).unwrap().0, order);
        assert_eq!(receive::<Report>(&mut line).unwrap().0, report);
    }

    // The worker can be built alone, or with the song reader's JSON
    // features. Neither build may mistake an object for a setting.
    #[test]
    fn only_a_number_can_set_a_plugin_value() {
        fn message(text: &str) -> Vec<u8> {
            let count = u32::try_from(text.len()).unwrap();
            [&count.to_le_bytes()[..], &[0; 4], text.as_bytes()].concat()
        }
        for key in [
            "$serde_json::private::Number",
            r"\u0024serde_json::private::Number",
        ] {
            let object = format!(r#"{{"{key}":"1"}}"#);
            let order = message(&format!(r#"{{"Read":[[42,{object}]]}}"#));
            receive::<Order>(&mut order.as_slice()).unwrap_err();
            let report = message(&format!(r#"{{"Understood":{object}}}"#));
            receive::<Report>(&mut report.as_slice()).unwrap_err();

            let reading =
                format!(r#"{{"extra":{object},"value":0.09448818897637795,"words":"{key}"}}"#);
            let report = message(&format!(r#"{{"Read":[{reading}]}}"#));
            let (said, _) = receive::<Report>(&mut report.as_slice()).unwrap();
            let expected = Reading {
                value: 12.0 / 127.0,
                words: "$serde_json::private::Number".into(),
            };
            assert_eq!(said, Report::Read(vec![Some(expected)]));
        }
    }

    #[test]
    fn nonsense_is_an_error_and_takes_no_room() {
        let mut long = &[255; 64][..];
        receive::<Report>(&mut long).unwrap_err();
        // It says that there is a lot more than there is.
        let mut cut = [&2_u32.to_le_bytes()[..], &STATE.to_le_bytes(), b"{}"].concat();
        cut.extend([0; 9]);
        let cut = receive::<Report>(&mut &cut[..]).unwrap_err();
        assert_eq!(cut.kind(), io::ErrorKind::UnexpectedEof);
        let mut line = vec![];
        send(&mut line, &"hello", &[]).unwrap();
        receive::<Report>(&mut &line[..]).unwrap_err();
        let before = line.clone();
        send(&mut line, &0, &vec![0; STATE as usize + 1]).unwrap_err();
        assert_eq!(line, before, "reject before writing any part of the header");
    }
}
