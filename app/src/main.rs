// Release builds on Windows open no console next to the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// The Connect button: takes the typed address, returns the text to show.
#[tauri::command]
fn connect(address: &str) -> String {
    electrum::connect(address)
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![connect])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}
