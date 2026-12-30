//! Tools for the tests. Nothing in here ships.

mod server;
#[cfg(target_os = "linux")]
mod window;

pub use server::{Identity, Server, TlsVersion, reply};
#[cfg(target_os = "linux")]
pub use window::Window;
