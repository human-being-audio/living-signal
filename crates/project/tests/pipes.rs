//! Files that aren't what they seem. This is in a file by itself, because it starts another
//! program. For a moment that has everything that is open here, also the lock of a file
//! that another test has just let go of.
#![cfg(unix)]

use std::{fs, process::Command, sync::mpsc::channel, thread, time::Duration};

use project::{Checked, SoundFile};

/// Whoever opens a pipe waits until somebody writes into it.
#[test]
fn a_pipe_is_never_opened() {
    let path = std::env::temp_dir().join(format!("pipe-{}", std::process::id()));
    let made = Command::new("mkfifo").arg(&path).status();
    assert!(made.unwrap().success());
    let (tell, told) = channel();
    let pipe = path.clone();
    thread::spawn(move || {
        let checked = Checked::default();
        let all = [
            checked.read(&pipe).err(),
            checked.hash_of(&pipe).err(),
            SoundFile::open(&pipe).err(),
        ];
        tell.send(all.map(|error| error.map(|error| error.to_string())))
    });
    let said = told.recv_timeout(Duration::from_secs(5));
    let refused = Some("this is not a file".to_owned());
    assert_eq!(said, Ok([refused.clone(), refused.clone(), refused]));
    fs::remove_file(path).unwrap();
}
