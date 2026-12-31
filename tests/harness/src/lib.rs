//! Tools for the tests. Nothing in here ships.

mod app;
mod server;
#[cfg(target_os = "linux")]
mod window;

use std::thread::sleep;
use std::time::{Duration, Instant};

pub use app::{App, Connection};
pub use server::{Identity, Server, TlsVersion, reply};
#[cfg(target_os = "linux")]
pub use window::Window;

/// How long the app, a window, an element or a text may take to appear. The first start on one of
/// GitHub's machines is slow.
const PATIENCE: Duration = Duration::from_secs(60);

fn wait_until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(Instant::now() < deadline, "gave up waiting for {what}");
        sleep(Duration::from_millis(50));
    }
}
