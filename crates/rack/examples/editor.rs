//! Shows the window of one plugin without a song, and says what comes of it. The
//! plugin is part of a name, or the whole path of a file.
//!
//! ```sh
//! cargo build --release -p plugin-worker
//! cargo run --release -p rack --example editor -- "pro-c 2" 20
//! ```

#![expect(clippy::print_stdout, reason = "it is a report")]

use std::{
    env,
    error::Error,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use plugins::{Plugin, Report, Wanted, scan};

const LONG: Duration = Duration::from_secs(30);

fn main() -> Result<(), Box<dyn Error>> {
    // Examples are built one folder further down.
    let own = env::current_exe()?;
    let built = own.parent().and_then(Path::parent);
    let worker = built.ok_or("there is no folder")?.join("plugin-worker");
    let name = env::args().nth(1).ok_or("say which plugin")?;
    let given = PathBuf::from(&name);
    let name = name.to_lowercase();
    let longest = env::args().nth(2).map_or(Ok(20), |text| text.parse())?;
    let mut files = rack::folders().into_iter().flat_map(|f| rack::files(&f));
    let path = files.find(|file| file.to_string_lossy().to_lowercase().contains(&name));
    let given = given.is_absolute().then_some(given);
    let path = given.or(path).ok_or("there is no such plugin")?;
    let found = scan(&worker, &path, LONG)?;
    let found = found.first().ok_or("there is nothing in it")?;
    let wanted = Wanted {
        path: &path,
        id: &found.id,
        rate: 48_000,
        state: None,
        offline: false,
    };
    let mut plugin = Plugin::start(&worker, &wanted, LONG)?;
    println!("process {}", plugin.process().unwrap_or(0));
    println!("can be shown: {}", plugin.about().has_editor);
    let began = Instant::now();
    plugin.show(&found.name, LONG)?;
    println!("shown after {} ms", began.elapsed().as_millis());
    while began.elapsed() < Duration::from_secs(longest) {
        for news in plugin.news()? {
            match news {
                Report::Changed => println!("changed, {} bytes", plugin.save(LONG)?.len()),
                news => println!("{news:?}"),
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}
