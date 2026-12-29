//! No device is queried here.
use std::{fs, sync::mpsc::channel, time::Duration};

use studio::{Buffer, Destination, Output};

use super::{Streams, preference::Preference, requests::Requests};

#[test]
fn only_a_working_request_is_kept_for_next_time() {
    let path = std::env::temp_dir().join(format!("Buffer-{}", project::Id::new()));
    let mut choice = Preference::<Buffer>::read(path.clone());
    assert_eq!(choice.request.frames(), 256);
    choice.request = Buffer::Frames64;
    choice.confirm(128); // The device rounded up.
    choice.request = Buffer::Frames32;
    choice.confirm(0); // This one never started.
    choice.save().unwrap();
    let read = || Preference::<Buffer>::read(path.clone()).request.frames();
    assert_eq!(read(), 64);
    for bad in ["0", "7", "9999", "32\n128", "1024\0", "128 long"] {
        fs::write(&path, bad).unwrap();
        assert_eq!(read(), 256);
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn an_output_is_kept_by_what_tells_it_apart_and_by_its_name() {
    let path = std::env::temp_dir().join(format!("Output-{}", project::Id::new()));
    let output = |id: &str, name: &str| Output {
        id: id.into(),
        name: name.into(),
        channels: 8,
        is_system: false,
    };
    let read = || Preference::<Destination>::read(path.clone()).request;
    assert_eq!(read(), Destination::System);
    let to = output("USB:0a:1,2", "Zoë’s interface").pairs()[1].clone();
    let mut choice = Preference::<Destination>::read(path.clone());
    choice.request = to.clone();
    choice.confirm(256);
    choice.save().unwrap();
    let words = fs::read_to_string(&path).unwrap();
    assert_eq!(words, "3\nUSB:0a:1,2\nZoë’s interface 3 and 4");
    assert_eq!(read(), to);
    // It has to be named even if it isn't there.
    assert_eq!(read().name(), "Zoë’s interface 3 and 4");

    let mut choice = Preference::<Destination>::read(path.clone());
    choice.request = Destination::System;
    choice.confirm(256);
    choice.save().unwrap();
    assert_eq!(read(), Destination::System);

    let long = format!("1\nid\n{}", "x".repeat(2_000));
    let bad = [
        "3",
        "3\nid",
        "3\nid\n",
        "3\n\nname",
        "0\nid\nname",
        "2\nid\nname",
        "+3\nid\nname",
        "65536\nid\nname",
        "-1\nid\nname",
        "1\nid\nna\nme",
        "1\ni\0d\nname",
        &long,
    ];
    for bad in bad {
        fs::write(&path, bad).unwrap();
        assert_eq!(read(), Destination::System, "{bad:?}");
    }
    fs::write(&path, b"1\nid\n\xff").unwrap();
    assert_eq!(read(), Destination::System);
    fs::remove_file(path).unwrap();
}

/// The stream before is what the count of frames is about, not the next one.
#[test]
fn only_an_output_that_was_heard_itself_is_kept_for_next_time() {
    let folder = std::env::temp_dir().join(format!("Outputs-{}", project::Id::new()));
    let output = |id: &str| Output {
        id: id.into(),
        name: id.into(),
        channels: 4,
        is_system: false,
    };
    let to = |id: &str| output(id).pairs()[0].clone();
    let kept = |requests: &Requests| {
        requests.save();
        Requests::read(&folder).output.request
    };
    let mut requests = Requests::read(&folder);
    requests.output.request = to("one");
    requests.look(256, || vec![output("one")]);
    assert_eq!(requests.goes, to("one"));
    assert_eq!(kept(&requests), Destination::System, "it hasn't played yet");
    // It has played by now, and is pulled out.
    requests.look(256, Vec::new);
    assert_eq!(requests.goes, Destination::System);
    assert_eq!(kept(&requests), to("one"));
    // The next one was never there, and the one of the system stood in for it.
    let mut requests = Requests::read(&folder);
    requests.output.request = to("two");
    requests.look(0, Vec::new);
    requests.look(256, || vec![output("two")]);
    assert_eq!(requests.goes, to("two"));
    assert_eq!(kept(&requests), to("one"));
    requests.confirm(256);
    assert_eq!(kept(&requests), to("two"));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn neither_stream_reopens_while_the_old_device_is_busy() {
    let mut streams = Streams::default();
    let (done, old) = channel();
    let (ready, starting) = channel();
    streams.start(move || {
        old.recv().unwrap();
    });
    streams.next();
    for side in [0, 1] {
        let ready = ready.clone();
        streams.start(move || ready.send(side).unwrap());
    }
    assert_eq!(
        starting.recv_timeout(Duration::from_millis(30)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    );
    done.send(()).unwrap();
    let mut sides = [0; 2];
    for side in &mut sides {
        *side = starting.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    sides.sort_unstable();
    assert_eq!(sides, [0, 1]);
}
