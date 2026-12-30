//! An Electrum server with a script instead of a blockchain, over real TLS on this computer.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle, sleep};
use std::time::Duration;

use rcgen::{CertificateParams, KeyPair, date_time_ymd};
use rustls::crypto::aws_lc_rs::{default_provider, sign::any_supported_type};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::sign::{CertifiedKey, SingleCertAndKey};
use rustls::version::{TLS12, TLS13};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};

/// How long a client may stay connected without a word. Only a broken test waits this long.
const PATIENCE: Duration = Duration::from_secs(20);

/// What a server shows and what it holds: a certificate, and a private key that may not fit it.
pub struct Identity {
    certificate: CertificateDer<'static>,
    pem: String,
    key: KeyPair,
}

impl Identity {
    /// A new self-signed certificate with its own key.
    pub fn new() -> Self {
        Self::with_params(CertificateParams::default())
    }

    /// The same, but the certificate ran out in 2020.
    pub fn expired() -> Self {
        let mut params = CertificateParams::default();
        params.not_before = date_time_ymd(2019, 1, 1);
        params.not_after = date_time_ymd(2020, 1, 1);
        Self::with_params(params)
    }

    /// Someone who copied this certificate, which is public, but has only a key of their own.
    pub fn impostor(&self) -> Self {
        Self {
            certificate: self.certificate.clone(),
            pem: self.pem.clone(),
            key: new_key(),
        }
    }

    /// The certificate as the text of the file that a person picks.
    pub fn pem(&self) -> &str {
        &self.pem
    }

    fn with_params(params: CertificateParams) -> Self {
        let key = new_key();
        let certificate = params.self_signed(&key).expect("a certificate");
        Self {
            certificate: certificate.der().clone(),
            pem: certificate.pem(),
            key,
        }
    }
}

impl Default for Identity {
    fn default() -> Self {
        Self::new()
    }
}

fn new_key() -> KeyPair {
    KeyPair::generate().expect("a key pair")
}

/// The TLS version a server insists on.
#[derive(Clone, Copy, Debug)]
pub enum TlsVersion {
    V1_2,
    V1_3,
}

/// A running server. It takes one connection at a time.
pub struct Server {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Vec<Value>>,
}

impl Server {
    /// Speaks TLS 1.3 as `identity` and lets `script` answer every request. The script writes
    /// what it likes, or nothing. If it returns an error, the connection ends there.
    pub fn start(
        identity: &Identity,
        script: impl FnMut(&Value, &mut dyn Write) -> io::Result<()> + Send + 'static,
    ) -> Self {
        Self::start_with(TlsVersion::V1_3, identity, script)
    }

    /// Like [`Server::start`], with a TLS version of your choice.
    pub fn start_with(
        version: TlsVersion,
        identity: &Identity,
        mut script: impl FnMut(&Value, &mut dyn Write) -> io::Result<()> + Send + 'static,
    ) -> Self {
        let config = Arc::new(tls_config(version, identity));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
        let address = listener.local_addr().expect("its address");
        listener.set_nonblocking(true).expect("a listener to poll");

        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            let mut requests = Vec::new();
            loop {
                match listener.accept() {
                    // An error here is a client that hung up, which many tests are about.
                    Ok((client, _)) => {
                        let _ = serve(client, &config, &mut script, &mut requests);
                    }
                    Err(_) if stopped.load(Ordering::Relaxed) => return requests,
                    Err(_) => sleep(Duration::from_millis(5)),
                }
            }
        });
        Self {
            address,
            stop,
            thread,
        }
    }

    /// An ordinary server that says it is called `name` and speaks protocol 1.4.
    pub fn named(identity: &Identity, name: &'static str) -> Self {
        Self::start(identity, move |request, out| {
            out.write_all(reply(request, &json!([name, "1.4"])).as_bytes())
        })
    }

    /// Its address, as a person would type it.
    pub fn address(&self) -> String {
        self.address.to_string()
    }

    /// Stops the server and returns every request it got, on all connections.
    pub fn requests(self) -> Vec<Value> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.join().expect("the script did not panic")
    }
}

/// The line that answers `request` with `result`.
pub fn reply(request: &Value, result: &Value) -> String {
    let line = json!({ "jsonrpc": "2.0", "id": request["id"], "result": result });
    format!("{line}\n")
}

fn tls_config(version: TlsVersion, identity: &Identity) -> ServerConfig {
    let versions = match version {
        TlsVersion::V1_2 => [&TLS12],
        TlsVersion::V1_3 => [&TLS13],
    };
    let key = PrivateKeyDer::Pkcs8(identity.key.serialize_der().into());
    let key = any_supported_type(&key).expect("a key that can sign");
    // Put together by hand: rustls's own way refuses a key that doesn't fit the certificate.
    let shown = CertifiedKey::new(vec![identity.certificate.clone()], key);
    ServerConfig::builder_with_provider(Arc::new(default_provider()))
        .with_protocol_versions(&versions)
        .expect("a TLS version that rustls knows")
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(SingleCertAndKey::from(shown)))
}

fn serve(
    client: TcpStream,
    config: &Arc<ServerConfig>,
    script: &mut impl FnMut(&Value, &mut dyn Write) -> io::Result<()>,
    requests: &mut Vec<Value>,
) -> io::Result<()> {
    client.set_nonblocking(false)?;
    client.set_read_timeout(Some(PATIENCE))?;
    client.set_write_timeout(Some(PATIENCE))?;
    let tls = ServerConnection::new(Arc::clone(config)).expect("a usable TLS setup");
    let mut stream = BufReader::new(StreamOwned::new(tls, client));
    let mut line = String::new();
    while stream.read_line(&mut line)? > 0 {
        let request = serde_json::from_str(&line)?;
        line.clear();
        let answered = script(&request, stream.get_mut());
        requests.push(request);
        answered?;
        stream.get_mut().flush()?;
    }
    Ok(())
}
