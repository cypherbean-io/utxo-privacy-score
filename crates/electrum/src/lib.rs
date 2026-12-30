//! The connection to your own Electrum server: address rule, certificate, TLS, the seven calls
//! and their limits (`SPEC.md` 3.2). No files in here.

/// Connects to the server at `address` and says how it went, in words for the window.
///
/// Slice S1 builds this. Until then the answer is the same for every address, and nothing
/// connects.
pub fn connect(_address: &str) -> String {
    "This version can't connect to a server yet.".to_owned()
}
