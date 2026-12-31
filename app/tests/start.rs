//! Starts the real app on every system, and watches it from outside.
//!
//! It tests the app that cargo built, or the one that `APP_TO_TEST` names with its full path: CI
//! points it at the file that people download.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use harness::App;

/// How long to watch the app once its page has a process.
const WATCH: Duration = Duration::from_secs(10);

/// Starts the app with a home folder of its own, so that the tests here can run side by side.
fn start(test: &str) -> App {
    let app = env::var_os("APP_TO_TEST").map_or_else(
        || PathBuf::from(env!("CARGO_BIN_EXE_utxo-privacy-score")),
        PathBuf::from,
    );
    println!("testing {}", app.display());
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = fs::remove_dir_all(&home); // left over from the last run
    App::start(&app, &home)
}

#[test]
fn the_app_starts_and_stays_open() {
    let mut app = start("starts_and_stays_open");

    sleep(WATCH);

    app.assert_open();
}

#[test]
fn the_running_apps_connections_are_listed() {
    let mut app = start("connections_are_listed");

    let mut seen = BTreeSet::new();
    let end = Instant::now() + WATCH;
    while Instant::now() < end {
        seen.extend(app.connections());
        sleep(Duration::from_millis(200));
    }

    app.assert_open();
    println!("{} connections", seen.len());
    for connection in &seen {
        println!("{}: {}", connection.process, connection.socket);
    }
    // Microsoft's WebView2 sends diagnostic data of its own (SPEC.md 4). It is listed above, but
    // it isn't ours to switch off.
    let ours: Vec<_> = seen
        .iter()
        .filter(|c| !(cfg!(windows) && c.process == "msedgewebview2.exe"))
        .collect();
    assert!(ours.is_empty(), "{ours:#?}");
}
