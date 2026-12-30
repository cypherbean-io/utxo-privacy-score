//! Drives the real window, from the typed text to the answer on the screen.
#![cfg(target_os = "linux")]

use std::fs;
use std::path::Path;

use harness::{Identity, Server, Window};

#[test]
fn connects_to_the_server_with_the_picked_certificate_and_names_it() {
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("connects_and_names_it");
    let _ = fs::remove_dir_all(&home); // left over from the last run
    fs::create_dir_all(&home).expect("create the app's home folder");
    let identity = Identity::new();
    let server = Server::named(&identity, "Scripted 1.0");
    let certificate = home.join("server.crt");
    fs::write(&certificate, identity.pem()).expect("write the certificate file");
    let window = Window::open(Path::new(env!("CARGO_BIN_EXE_utxo-privacy-score")), &home);

    window.type_into("#address", &server.address());
    // Typing a path is how WebDriver picks a file.
    window.type_into("#certificate", certificate.to_str().expect("a plain path"));
    window.click("#connect");

    assert_eq!(
        window.wait_for_text("#answer"),
        "Connected to Scripted 1.0."
    );
}
