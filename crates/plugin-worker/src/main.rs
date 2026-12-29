//! Runs one plugin for the program that started it, which talks to it over its
//! input. It ends when that does.

#[cfg(test)]
mod allocation;
mod clap;
#[cfg_attr(target_os = "macos", path = "editor_mac.rs")]
#[cfg_attr(not(target_os = "macos"), path = "editor_none.rs")]
mod editor;
mod gesture;
mod plugin;
mod ports;
mod serve;
mod thread;
mod vst3;
mod vst3_objects;

use std::{
    error::Error,
    io::{self, Read, Write},
    path::Path,
    sync::mpsc::channel,
    thread as threads,
};

use plugins::{Found, Order, Report, leave, receive, send};

use crate::{clap::Clap, serve::serve, vst3::Vst3};

type Anything = Box<dyn Error>;
type Line = (Box<dyn Read + Send>, Box<dyn Write + Send>);

/// What the host is called. It has no name yet, so this says what it is.
const HOST: &str = "Unnamed Studio";

fn main() {
    let Ok((mut from, mut to)) = line() else {
        return;
    };
    let (order, orders) = channel();
    threads::spawn(move || {
        while let Ok(said) = receive(&mut from) {
            if order.send(said).is_err() {
                return;
            }
        }
        // Nobody should outlive the program that started them.
        leave();
    });
    let went = match orders.recv() {
        Ok((Order::Scan { path }, _)) => scan(&path).map(|found| {
            let _gone = send(&mut to, &Report::Found(found), &[]);
        }),
        Ok((
            Order::Load {
                path,
                id,
                memory,
                rate,
                offline,
                patch,
            },
            state,
        )) => {
            let how = serve::Load {
                rate,
                offline,
                memory: &memory,
                state: &state,
                patch,
                positional: is_vst3(&path),
            };
            if is_vst3(&path) {
                let plugin = Vst3::load(&path, &id, offline);
                plugin.and_then(|plugin| serve(plugin, how, &orders, &mut to))
            } else {
                let plugin = Clap::load(&path, &id, offline);
                plugin.and_then(|plugin| serve(plugin, how, &orders, &mut to))
            }
        }
        _ => Ok(()),
    };
    if let Err(why) = went {
        let why = why.to_string();
        let _gone = send(&mut to, &Report::Stopped { why }, &[]);
    }
    // Leaving the usual way would run code that plugins have left behind, long
    // after they have been put away. Many crash.
    leave();
}

/// The line to whoever started this.
#[cfg(unix)]
fn line() -> io::Result<Line> {
    use std::os::{fd::AsFd, unix::net::UnixStream};
    let line = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    Ok((Box::new(line.try_clone()?), Box::new(line)))
}

#[cfg(not(unix))]
fn line() -> io::Result<Line> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

fn is_vst3(path: &Path) -> bool {
    path.extension().is_some_and(|ending| ending == "vst3")
}

fn scan(path: &Path) -> Result<Vec<Found>, Anything> {
    if is_vst3(path) {
        vst3::scan(path)
    } else {
        clap::scan(path)
    }
}
