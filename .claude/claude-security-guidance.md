# Security guidance for this repository

<!-- Read by the security-guidance plugin's model-backed reviews. Combined cap
     across all locations is 8 KB. Keep it to rules specific to THIS repo — the
     plugin already carries a general vulnerability checklist. -->

## Data handling
- Never log request bodies, `email`, `password`, `token`, or any `*_secret` field at any
  level.
- `SPEC.md` section 4 says what data the app touches and for how long. A coin (`txid:vout`), its
  transactions, Bitcoin addresses, amounts and the result stay in memory: never in a file, a log, an
  error text or a panic message. Only the server's IP address and port, and its certificate, are
  saved.
- Read server messages into typed structs, never into `serde_json::Value`: 32 MB of JSON, the
  limit for one answer, can take 3 GB of memory as a `Value`.

## Authorization
- The app has no accounts. What it must check is the server: no request is sent before the server
  has shown exactly the picked certificate and proved that it holds the private key. A way to skip
  this check is a finding.
- The app connects only to the address the user entered, and only after the address rule in
  `crates/electrum/src/address.rs` accepted it. It never looks up a name.
- The page can call only the five commands in `SPEC.md` 3.1. A sixth command, a Tauri plugin or a
  `capabilities/` folder is a finding.

## Cryptography
- Token and signature comparison uses a constant-time function, never `===` or `==`.
- No homemade crypto. Use the platform library.

## Dependencies
- A new runtime dependency is a finding unless the diff includes a justification comment.
- Any package with a postinstall script is a finding.
