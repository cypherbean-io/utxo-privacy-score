// Release builds on Windows open no console next to the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use electrum::Limits;

/// The Connect button: takes the typed address and the text of the picked certificate file,
/// returns the text to show.
#[tauri::command]
async fn connect(address: String, certificate: String) -> String {
    // The network code blocks, so it gets a thread of its own and the window stays alive.
    tauri::async_runtime::spawn_blocking(move || {
        match electrum::connect(&address, &certificate, Limits::default()) {
            Ok(server) => format!("Connected to {}.", server.server_name()),
            Err(refusal) => refusal.to_string(),
        }
    })
    .await
    .unwrap_or_else(|_| "The app made a mistake, so it could not connect.".to_owned())
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![connect])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}
