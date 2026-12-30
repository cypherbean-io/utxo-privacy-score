//! The scoring rules, the trace back through earlier coins, and the words for each finding
//! (`SPEC.md` 3.3).
//!
//! No network, files or clock in here. Everything the rules need to know comes in through one
//! trait, so they can be tested without a server.
