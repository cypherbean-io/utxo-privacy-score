//! The connection to your own Electrum server: address rule, certificate, TLS, the seven calls
//! and their limits (`SPEC.md` 3.2). No files in here.

mod address;
mod certificate;
mod connection;

use std::fmt;
use std::time::Duration;

pub use connection::Connection;

/// Connects to the server at `address` (`IP:port`) if it has exactly the certificate in
/// `certificate`, the text of a PEM file.
pub fn connect(address: &str, certificate: &str, limits: Limits) -> Result<Connection, Refusal> {
    let address = address::parse(address).ok_or(Refusal::Address)?;
    let certificate = certificate::read(certificate)?;
    Connection::open(address, certificate, limits)
}

/// How much one answer may take.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub answer_time: Duration,
    pub answer_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            answer_time: Duration::from_secs(60),
            answer_bytes: 32_000_000,
        }
    }
}

/// Why there is no connection. Its text is what the window shows (`SPEC.md` 3.5). It never repeats
/// anything the person typed or the server sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Not `IP:port`, or neither on this computer nor in a private range.
    Address,
    /// The file is not a certificate in PEM format, or none was picked.
    NoCertificate,
    CertificateTooLarge,
    /// The file holds a private key.
    PrivateKey,
    /// The TLS library can't check this certificate's key.
    UnusableCertificate,
    NothingAnswers,
    /// The same on macOS, which may also have blocked the connection.
    LocalNetwork,
    /// Accepts the connection, then says nothing or hangs up.
    SilentPort,
    /// Answers, but not with TLS.
    NoTls,
    /// TLS, but no version or method in common.
    Tls,
    /// Another certificate, or no proof of the picked one's key.
    NotYourServer,
    /// No Electrum protocol 1.4.
    Protocol,
    TooSlow,
    TooLong,
    CutOff,
    /// Not JSON, or not what was asked for.
    Nonsense,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Address => {
                "Enter your server's IP address and port, like 192.168.1.10:50002 or \
                 [fd00::1]:50002. The app doesn't look up names and doesn't connect to public \
                 addresses. It accepts:\n\n\
                 This computer: 127.x.x.x, [::1] or localhost\n\
                 Home network or WireGuard: 10.x.x.x, 172.16.x.x to 172.31.x.x, 192.168.x.x, \
                 [fc...] or [fd...]\n\
                 Tailscale: 100.64.x.x to 100.127.x.x, or [fd...]"
            }
            Self::NoCertificate => {
                "Pick your server's certificate file. It is a text file with the line \
                 -----BEGIN CERTIFICATE----- in it."
            }
            Self::CertificateTooLarge => {
                "That file is too large for a certificate. Pick your server's certificate file, \
                 up to 64 kB."
            }
            Self::PrivateKey => {
                "That file holds a private key, which should stay on your server. Pick the file \
                 with only the certificate. The app kept nothing from this one."
            }
            Self::UnusableCertificate => {
                "The app can't check this certificate's key. That is so for version 1 \
                 certificates. Make a new one on your server, then pick cert.pem here:\n\n\
                 openssl req -x509 -newkey rsa:2048 -sha256 -nodes -days 3650 \
                 -subj \"/O=electrum\" \\\n  -keyout key.pem -out cert.pem"
            }
            Self::NothingAnswers => "Nothing answers there. Is your tunnel running?",
            Self::LocalNetwork => {
                "Nothing answers there. Is your tunnel running? If your server is on your home \
                 network, macOS may be keeping the app from it. Allow the app in System Settings, \
                 under Privacy & Security, Local Network, then connect again."
            }
            Self::SilentPort => {
                "Something accepts connections there, but never answers. Is your tunnel running, \
                 and is this your server's TLS port?"
            }
            Self::NoTls => "This port does not use TLS. Use your server's TLS port, often 50002.",
            Self::Tls => {
                "This port uses TLS, but no secure connection came about. The app needs TLS 1.2 \
                 or 1.3."
            }
            Self::NotYourServer => "This is not the server you picked the certificate for.",
            Self::Protocol => {
                "Your server refused version 1.4 of the Electrum protocol, the one this app speaks."
            }
            Self::TooSlow => "Your server took too long to answer.",
            Self::TooLong => "Your server's answer was too long, so the app stopped reading it.",
            Self::CutOff => "The connection ended in the middle of an answer.",
            Self::Nonsense => {
                "Your server sent something the app can't read. Is it an Electrum server?"
            }
        })
    }
}

impl std::error::Error for Refusal {}
