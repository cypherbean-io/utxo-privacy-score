//! One TLS connection to your server, and one question at a time over it (`SPEC.md` 3.2).

use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::client::Resumption;
use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, InvalidMessage, StreamOwned};
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::json;
use serde_json::value::RawValue;

use crate::certificate::Exactly;
use crate::{Limits, Refusal};

/// The version of the Electrum protocol that the app speaks.
const PROTOCOL: &str = "1.4";

/// A connection to your server, which has proved that it is yours.
pub struct Connection {
    stream: BufReader<StreamOwned<ClientConnection, Socket>>,
    limits: Limits,
    next_id: u64,
    server_name: String,
}

impl Connection {
    /// Connects to `address`. Sends nothing over it until the server has shown `certificate` and
    /// proved that it holds the private key.
    pub(crate) fn open(
        address: SocketAddr,
        certificate: CertificateDer<'static>,
        limits: Limits,
    ) -> Result<Self, Refusal> {
        let deadline = Instant::now() + limits.answer_time;
        let tcp = TcpStream::connect_timeout(&address, limits.answer_time)
            .map_err(|error| unanswered(error.kind()))?;
        // Requests are small and wait for their answer, so there is nothing to collect first.
        let _ = tcp.set_nodelay(true);
        let mut socket = Socket {
            tcp,
            deadline,
            heard: false,
        };

        // An IP address as the name: TLS then sends no name along.
        let name = ServerName::from(address.ip());
        let mut tls = ClientConnection::new(Arc::new(tls_config(certificate)), name)
            .map_err(|_| Refusal::Tls)?;
        while tls.is_handshaking() {
            if let Err(error) = tls.complete_io(&mut socket) {
                return Err(if socket.heard {
                    reason(&error)
                } else {
                    Refusal::SilentPort
                });
            }
        }

        let mut connection = Self {
            stream: BufReader::new(StreamOwned::new(tls, socket)),
            limits,
            next_id: 0,
            server_name: String::new(),
        };
        connection.server_name = connection.introduce()?;
        Ok(connection)
    }

    /// What the server calls itself.
    pub fn server_name(&self) -> &str {
        &self.server_name
    }

    /// Agrees on the protocol version and returns the server's name. A server without that
    /// version answers with an error or hangs up:
    /// <https://electrum-protocol.readthedocs.io/en/latest/protocol-methods.html#server-version>
    fn introduce(&mut self) -> Result<String, Refusal> {
        let params = ["utxo-privacy-score", PROTOCOL];
        match self.ask::<(String, String)>("server.version", &params)? {
            Answer::Result((name, version)) if version == PROTOCOL => Ok(presentable(&name)),
            Answer::Result(_) | Answer::Error | Answer::HungUp => Err(Refusal::Protocol),
        }
    }

    /// Sends one request and waits for its answer, whose result must be a `T`.
    fn ask<T: DeserializeOwned>(
        &mut self,
        method: &str,
        params: &[&str],
    ) -> Result<Answer<T>, Refusal> {
        let id = self.next_id;
        self.next_id += 1;
        self.stream.get_mut().sock.deadline = Instant::now() + self.limits.answer_time;

        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let server = self.stream.get_mut();
        let sent = server
            .write_all(format!("{request}\n").as_bytes())
            .and_then(|()| server.flush());
        if let Err(error) = sent {
            return nothing_or(reason(&error));
        }

        let mut allowance = self.limits.answer_bytes;
        loop {
            let mut line = Vec::new();
            let read = (&mut self.stream)
                .take(allowance)
                .read_until(b'\n', &mut line);
            let size = line.len() as u64;
            if line.last() != Some(&b'\n') {
                return match read {
                    Ok(_) if size == allowance => Err(Refusal::TooLong),
                    Err(error) if size == 0 => nothing_or(reason(&error)),
                    Err(error) => Err(reason(&error)),
                    Ok(_) if size == 0 => Ok(Answer::HungUp),
                    Ok(_) => Err(Refusal::CutOff),
                };
            }
            allowance -= size;

            let message: Message = serde_json::from_slice(&line).map_err(|_| Refusal::Nonsense)?;
            match message.id {
                Some(theirs) if theirs.get() == id.to_string() => {}
                // A server that can't read a request reports the error without its ID.
                None if message.error.is_some() => {}
                // News that nobody asked for
                _ => continue,
            }
            if message.error.is_some() {
                return Ok(Answer::Error);
            }
            let result = message.result.ok_or(Refusal::Nonsense)?;
            return serde_json::from_str(result.get())
                .map(Answer::Result)
                .map_err(|_| Refusal::Nonsense);
        }
    }
}

/// How the server answered a request.
enum Answer<T> {
    Result(T),
    /// It refused. Its reason is not read, because it could repeat what was asked.
    Error,
    /// It closed the connection instead.
    HungUp,
}

/// The parts of a message that count. serde_json skips the rest without storing it, however large
/// or deep: as a `serde_json::Value`, 32 MB of JSON can take 3 GB of memory.
#[derive(Deserialize)]
struct Message<'a> {
    #[serde(borrow)]
    id: Option<&'a RawValue>,
    error: Option<IgnoredAny>,
    #[serde(borrow)]
    result: Option<&'a RawValue>,
}

/// A server that hangs up before the first byte of an answer gave none.
fn nothing_or<T>(refusal: Refusal) -> Result<Answer<T>, Refusal> {
    match refusal {
        Refusal::CutOff => Ok(Answer::HungUp),
        other => Err(other),
    }
}

fn tls_config(certificate: CertificateDer<'static>) -> ClientConfig {
    let provider = Arc::new(default_provider());
    let verifier = Exactly {
        certificate,
        algorithms: provider.signature_verification_algorithms,
    };
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("aws-lc-rs has what TLS 1.2 and 1.3 need")
        .dangerous() // what rustls calls every check that isn't its own
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    // Every connection proves the certificate again.
    config.resumption = Resumption::disabled();
    config
}

/// Why no connection came about. macOS reports a connection that it blocked, because the person
/// hasn't let the app use the local network, as one without a way to the host. The same goes for a
/// server that is switched off, so it can't be told which one it was:
/// <https://developer.apple.com/forums/thread/776552>
fn unanswered(kind: ErrorKind) -> Refusal {
    match kind {
        ErrorKind::HostUnreachable if cfg!(target_os = "macos") => Refusal::LocalNetwork,
        _ => Refusal::NothingAnswers,
    }
}

/// Why reading or writing failed, for a server that has said something before.
fn reason(error: &io::Error) -> Refusal {
    let tls_error = error
        .get_ref()
        .and_then(|e| e.downcast_ref::<rustls::Error>());
    match tls_error {
        Some(rustls::Error::InvalidCertificate(_) | rustls::Error::NoCertificatesPresented) => {
            Refusal::NotYourServer
        }
        Some(rustls::Error::InvalidMessage(InvalidMessage::InvalidContentType)) => Refusal::NoTls,
        Some(_) => Refusal::Tls,
        None if error.kind() == ErrorKind::TimedOut => Refusal::TooSlow,
        None => Refusal::CutOff,
    }
}

/// The server's name with only printable ASCII, 40 characters at most.
fn presentable(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| (' '..='~').contains(c))
        .take(40)
        .collect();
    if name.trim().is_empty() {
        "a server without a name".to_owned()
    } else {
        name
    }
}

/// A TCP connection that fails once its deadline has passed, however busy the server keeps it.
struct Socket {
    tcp: TcpStream,
    deadline: Instant,
    /// Whether the server has sent anything yet.
    heard: bool,
}

impl Socket {
    fn time_left(&self) -> io::Result<Duration> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        Ok(left)
    }
}

/// Linux and macOS call a timeout `WouldBlock`, which rustls takes for "try again".
fn timed_out(error: io::Error) -> io::Error {
    match error.kind() {
        ErrorKind::WouldBlock => ErrorKind::TimedOut.into(),
        _ => error,
    }
}

impl Read for Socket {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.tcp.set_read_timeout(Some(self.time_left()?))?;
        let size = self.tcp.read(buffer).map_err(timed_out)?;
        self.heard |= size > 0;
        Ok(size)
    }
}

impl Write for Socket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.tcp.set_write_timeout(Some(self.time_left()?))?;
        self.tcp.write(bytes).map_err(timed_out)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::unanswered;
    use crate::Refusal;
    use std::io::ErrorKind;

    #[test]
    fn a_connection_that_macos_blocks_is_told_apart() {
        let blocked = if cfg!(target_os = "macos") {
            Refusal::LocalNetwork
        } else {
            Refusal::NothingAnswers
        };
        assert_eq!(unanswered(ErrorKind::HostUnreachable), blocked);
        for other in [ErrorKind::ConnectionRefused, ErrorKind::TimedOut] {
            assert_eq!(unanswered(other), Refusal::NothingAnswers, "{other}");
        }
    }

    #[test]
    fn a_blocked_connection_says_where_to_allow_it() {
        let words = Refusal::LocalNetwork.to_string();
        for part in [
            "Is your tunnel running?",
            "System Settings",
            "Privacy & Security",
            "Local Network",
        ] {
            assert!(words.contains(part), "{part} is not in: {words}");
        }
    }
}
