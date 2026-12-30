//! Drives the real window, from the typed text to the answer on the screen.
#![cfg(target_os = "linux")]

use std::fs;
use std::path::Path;

use harness::Window;

#[test]
fn pressing_connect_shows_the_answer() {
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pressing_connect_shows_the_answer");
    let _ = fs::remove_dir_all(&home); // left over from the last run
    let window = Window::open(Path::new(env!("CARGO_BIN_EXE_utxo-privacy-score")), &home);

    window.type_into("#address", "127.0.0.1:50002");
    window.click("#connect");

    assert_eq!(
        window.wait_for_text("#answer"),
        "This version can't connect to a server yet."
    );
}
