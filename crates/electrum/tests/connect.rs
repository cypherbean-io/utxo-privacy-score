//! Connects to a scripted server over real TLS (`SPEC.md` 3.2 and 3.5).

#[cfg(target_os = "linux")]
use std::env;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener};
#[cfg(target_os = "linux")]
use std::process::Command;
use std::thread::{self, sleep};
use std::time::Duration;

use electrum::{Limits, Refusal};
use harness::{Identity, Server, TlsVersion, reply};
use serde_json::json;

/// A version 1 certificate, which rcgen can't make. Made with `openssl x509 -req`, and its
/// private key was deleted.
const VERSION_1: &str = "-----BEGIN CERTIFICATE-----
MIIBIDCBxwIUXF8uyEvjZkPgkYy+V7XBCEUCjEowCgYIKoZIzj0EAwIwEzERMA8G
A1UECgwIZWxlY3RydW0wHhcNMjYxMjMwMTYzNzUwWhcNMzYxMjI3MTYzNzUwWjAT
MREwDwYDVQQKDAhlbGVjdHJ1bTBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABCC1
+alM4xY5lyGMTm+YREirE3BsS+qEXjPYM/h6jC8bdHUbwCEsjEkJzwBNg4ofjAdi
SH0Xi6lDY1fFdzvvEUEwCgYIKoZIzj0EAwIDSAAwRQIgP12L5tn52b9QURsBbBit
Nk3ZFOC1w4MBdNOU/BFjqAYCIQCqJ+U2BdKUS3WBluEHNHRPWHgHLw+aYQn1Eab2
PEqw9g==
-----END CERTIFICATE-----
";

/// The name of the server at `address`, or why there is none.
fn connect(address: &str, certificate: &str) -> Result<String, Refusal> {
    connect_within(Limits::default(), address, certificate)
}

fn connect_within(limits: Limits, address: &str, certificate: &str) -> Result<String, Refusal> {
    electrum::connect(address, certificate, limits).map(|c| c.server_name().to_owned())
}

/// Limits that a test about a slow server, or one that should never be reached, can afford to hit.
fn impatient() -> Limits {
    Limits {
        answer_time: Duration::from_millis(300),
        ..Limits::default()
    }
}

/// A port on this computer that nobody serves yet, and its address.
fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
    let address = listener.local_addr().expect("its address").to_string();
    (listener, address)
}

/// A port that sends `greeting` as it is to whoever connects, then hangs up.
fn port_that_says(greeting: &'static [u8]) -> String {
    let (listener, address) = listen();
    thread::spawn(move || {
        let (mut client, _) = listener.accept().expect("a client");
        let _ = client.write_all(greeting);
        let _ = client.shutdown(Shutdown::Write);
        let _ = client.read_to_end(&mut Vec::new());
    });
    address
}

#[test]
fn connects_when_the_server_has_the_picked_certificate() {
    let identity = Identity::new();
    for version in [TlsVersion::V1_2, TlsVersion::V1_3] {
        let server = Server::start_with(version, &identity, |request, out| {
            out.write_all(reply(request, &json!(["Scripted 1.0", "1.4"])).as_bytes())
        });

        let name = connect(&server.address(), identity.pem());

        assert_eq!(name, Ok("Scripted 1.0".to_owned()), "{version:?}");
        let requests = server.requests();
        assert_eq!(requests.len(), 1, "{version:?}");
        assert_eq!(requests[0]["method"], "server.version", "{version:?}");
        assert_eq!(requests[0]["params"][1], "1.4", "{version:?}");
    }
}

#[test]
fn refuses_a_different_certificate() {
    let server = Server::named(&Identity::new(), "Scripted 1.0");

    let refusal = connect(&server.address(), Identity::new().pem()).unwrap_err();

    assert_eq!(
        refusal.to_string(),
        "This is not the server you picked the certificate for."
    );
    assert!(server.requests().is_empty(), "it was sent a request");
}

#[test]
fn refuses_the_picked_certificate_without_its_private_key() {
    let identity = Identity::new();
    for version in [TlsVersion::V1_2, TlsVersion::V1_3] {
        let server = Server::start_with(version, &identity.impostor(), |request, out| {
            out.write_all(reply(request, &json!(["Impostor", "1.4"])).as_bytes())
        });

        let answer = connect(&server.address(), identity.pem());

        assert_eq!(answer, Err(Refusal::NotYourServer), "{version:?}");
        assert!(server.requests().is_empty(), "{version:?}: got a request");
    }
}

#[test]
fn accepts_an_expired_picked_certificate() {
    let identity = Identity::expired();
    let server = Server::named(&identity, "Scripted 1.0");

    let name = connect(&server.address(), identity.pem());

    assert_eq!(name, Ok("Scripted 1.0".to_owned()));
}

#[test]
fn refuses_a_version_1_certificate_and_says_how_to_make_a_new_one() {
    let refusal = connect("127.0.0.1:50002", VERSION_1).unwrap_err();

    assert_eq!(refusal, Refusal::UnusableCertificate);
    let words = refusal.to_string();
    assert!(words.contains("version 1"), "{words}");
    let command = "openssl req -x509 -newkey rsa:2048 -sha256 -nodes -days 3650 \
                   -subj \"/O=electrum\" \\\n  -keyout key.pem -out cert.pem";
    assert!(words.contains(command), "{words}");
}

#[test]
fn uses_the_first_certificate_in_the_file() {
    let (first, second) = (Identity::new(), Identity::new());
    let file = format!("{}{}", first.pem(), second.pem());
    let its_server = Server::named(&first, "First");
    let other_server = Server::named(&second, "Second");

    assert_eq!(
        connect(&its_server.address(), &file),
        Ok("First".to_owned())
    );
    assert_eq!(
        connect(&other_server.address(), &file),
        Err(Refusal::NotYourServer)
    );
}

#[test]
fn refuses_a_file_without_a_certificate() {
    let garbage = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
    let not_base64 = "-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----\n";
    for file in ["", "hello", garbage, not_base64] {
        assert_eq!(
            connect("127.0.0.1:50002", file),
            Err(Refusal::NoCertificate),
            "{file:?}"
        );
    }
}

#[test]
fn refuses_a_certificate_file_over_64_kb() {
    let identity = Identity::new();
    let server = Server::named(&identity, "Scripted 1.0");
    let padded = |size: usize| format!("{:size$}", identity.pem());

    assert_eq!(
        connect(&server.address(), &padded(64_001)),
        Err(Refusal::CertificateTooLarge)
    );
    assert_eq!(
        connect(&server.address(), &padded(64_000)),
        Ok("Scripted 1.0".to_owned())
    );
}

#[test]
fn refuses_a_file_with_a_private_key_in_it() {
    let certificate = Identity::new();
    for kind in ["", "RSA ", "EC ", "ENCRYPTED ", "OPENSSH "] {
        // Only the marker lines: the file is refused for them, whatever is in between.
        let marker = |end: &str| format!("-----{end} {kind}PRIVATE KEY-----\n");
        let file = format!("{}{}{}", certificate.pem(), marker("BEGIN"), marker("END"));
        assert_eq!(
            connect("127.0.0.1:50002", &file),
            Err(Refusal::PrivateKey),
            "{kind:?}"
        );
    }
}

#[test]
fn says_which_addresses_it_accepts() {
    let refusal = connect("8.8.8.8:50002", Identity::new().pem()).unwrap_err();

    assert_eq!(refusal, Refusal::Address);
    let words = refusal.to_string();
    for accepted in [
        "127.x.x.x",
        "[::1]",
        "localhost",
        "10.x.x.x",
        "172.16.x.x to 172.31.x.x",
        "192.168.x.x",
        "100.64.x.x to 100.127.x.x",
        "[fc...] or [fd...]",
    ] {
        assert!(words.contains(accepted), "{accepted} is not in: {words}");
    }
}

#[test]
fn refuses_any_other_address_before_connecting() {
    let identity = Identity::new();
    // Linux and macOS take 0.0.0.0 for this computer, so an attempt would show up here.
    let (listener, address) = listen();
    listener.set_nonblocking(true).expect("a listener to poll");
    let port = address.strip_prefix("127.0.0.1:").expect("a port");

    for host in [
        "0.0.0.0",
        "[::]",
        "[::ffff:0.0.0.0]",
        "8.8.8.8",
        "[::ffff:8.8.8.8]",
        "169.254.1.1",
        "[2001:4860:4860::8888]",
    ] {
        let answer = connect_within(impatient(), &format!("{host}:{port}"), identity.pem());
        assert_eq!(answer, Err(Refusal::Address), "{host}");
    }
    let nobody = listener.accept().expect_err("nobody connected");
    assert_eq!(nobody.kind(), ErrorKind::WouldBlock);
}

#[test]
fn refuses_names_without_looking_them_up() {
    // `a_refused_address_causes_no_connection_and_no_lookup` shows that none is looked up.
    let identity = Identity::new();
    for name in ["example.com", "localhost.example.com", "node.local", "node"] {
        for typed in [format!("{name}:50002"), name.to_owned()] {
            let answer = connect_within(impatient(), &typed, identity.pem());
            assert_eq!(answer, Err(Refusal::Address), "{typed}");
        }
    }
}

#[test]
fn takes_localhost_for_this_computer() {
    let identity = Identity::new();
    let server = Server::named(&identity, "Scripted 1.0");
    let address = server.address().replace("127.0.0.1", "localhost");

    let name = connect(&address, identity.pem());

    assert_eq!(name, Ok("Scripted 1.0".to_owned()));
}

#[cfg(target_os = "linux")]
#[test]
fn does_not_look_up_localhost() {
    let trace = trace_of("openat", "takes_localhost_for_this_computer");

    // Every program opens some files. A lookup opens at least one of these two.
    assert!(trace.contains("openat("), "{trace:?}");
    assert!(!trace.contains("/etc/hosts"), "{trace}");
    assert!(!trace.contains("/etc/nsswitch.conf"), "{trace}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_refused_address_causes_no_connection_and_no_lookup() {
    // Connecting takes the first of these calls, and a name lookup takes the others as well.
    let calls = "connect,sendto,sendmsg,sendmmsg";
    // First a test that does connect, to know that the trace would show it.
    let trace = trace_of(calls, "says_when_nothing_answers");
    assert!(trace.contains("connect("), "{trace:?}");

    for test in [
        "refuses_any_other_address_before_connecting",
        "refuses_names_without_looking_them_up",
    ] {
        assert_eq!(trace_of(calls, test), "", "{test}");
    }
}

/// Runs one test of this file again, under `strace`, and returns those of its system calls that are
/// in `calls`. Fails without `strace`.
#[cfg(target_os = "linux")]
fn trace_of(calls: &str, test: &str) -> String {
    let run = Command::new("strace")
        .args(["-f", "-qqq", "-e", "signal=none"])
        .args(["-e", &format!("trace={calls}")])
        .arg(env::current_exe().expect("this test program"))
        .args(["--exact", test])
        .output()
        .expect("strace did not start, is it installed?");
    let report = String::from_utf8_lossy(&run.stdout);
    assert!(report.contains("1 passed"), "{test}: {report}");
    // strace writes to the error output, which a test that passes leaves empty.
    String::from_utf8_lossy(&run.stderr).into_owned()
}

#[test]
fn says_when_nothing_answers() {
    let (listener, address) = listen();
    drop(listener);

    let refusal = connect(&address, Identity::new().pem()).unwrap_err();

    assert_eq!(
        refusal.to_string(),
        "Nothing answers there. Is your tunnel running?"
    );
}

#[test]
fn says_when_the_port_does_not_use_tls() {
    let address = port_that_says(b"{\"jsonrpc\":\"2.0\",\"error\":\"what?\"}\n");

    let answer = connect(&address, Identity::new().pem());

    assert_eq!(answer, Err(Refusal::NoTls));
}

#[test]
fn says_when_the_server_has_no_tls_version_in_common() {
    // A TLS alert: fatal, protocol_version (RFC 8446, section 6).
    let address = port_that_says(&[21, 3, 3, 0, 2, 2, 70]);

    let answer = connect(&address, Identity::new().pem());

    assert_eq!(answer, Err(Refusal::Tls));
}

#[test]
fn says_when_the_port_hangs_up_without_a_word() {
    let address = port_that_says(b"");

    let answer = connect(&address, Identity::new().pem());

    assert_eq!(answer, Err(Refusal::SilentPort));
}

#[test]
fn gives_up_on_a_silent_or_endless_server() {
    let identity = Identity::new();

    // Silent from the start: the connection waits in line and nobody ever takes it.
    let (_listener, address) = listen();
    let answer = connect_within(impatient(), &address, identity.pem());
    assert_eq!(answer, Err(Refusal::SilentPort));

    // Silent once it is asked something.
    let server = Server::start(&identity, |_, _| Ok(()));
    let answer = connect_within(impatient(), &server.address(), identity.pem());
    assert_eq!(answer, Err(Refusal::TooSlow));

    // Always a little more, but never a whole answer.
    let server = Server::start(&identity, |_, out| {
        loop {
            out.write_all(b" ")?;
            out.flush()?;
            sleep(Duration::from_millis(10));
        }
    });
    let answer = connect_within(impatient(), &server.address(), identity.pem());
    assert_eq!(answer, Err(Refusal::TooSlow));

    // An answer without an end, as fast as it can.
    let server = Server::start(&identity, |_, out| {
        loop {
            out.write_all(&[b' '; 16_000])?;
        }
    });
    let answer = connect(&server.address(), identity.pem());
    assert_eq!(answer, Err(Refusal::TooLong));
}

#[test]
fn messages_nobody_asked_for_are_skipped() {
    let identity = Identity::new();
    let server = Server::start(&identity, |request, out| {
        out.write_all(b"{\"method\":\"blockchain.headers.subscribe\",\"params\":[]}\n")?;
        out.write_all(b"{\"id\":4000,\"result\":[\"Stale\",\"1.4\"]}\n")?;
        out.write_all(reply(request, &json!(["Scripted 1.0", "1.4"])).as_bytes())
    });

    let name = connect(&server.address(), identity.pem());

    assert_eq!(name, Ok("Scripted 1.0".to_owned()));
}

#[test]
fn messages_nobody_asked_for_count_towards_the_limits() {
    let identity = Identity::new();
    let server = Server::start(&identity, |_, out| {
        loop {
            out.write_all(b"{\"method\":\"blockchain.headers.subscribe\",\"params\":[]}\n")?;
        }
    });
    let limits = Limits {
        answer_bytes: 10_000,
        ..Limits::default()
    };

    let answer = connect_within(limits, &server.address(), identity.pem());

    assert_eq!(answer, Err(Refusal::TooLong));
}

#[test]
fn says_when_an_answer_is_cut_off_midway() {
    let identity = Identity::new();
    let server = Server::start(&identity, |_, out| {
        out.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":0,\"resu")?;
        out.flush()?;
        Err(io::Error::other("hang up"))
    });

    let answer = connect(&server.address(), identity.pem());

    assert_eq!(answer, Err(Refusal::CutOff));
}

#[test]
fn says_when_an_answer_makes_no_sense() {
    let identity = Identity::new();
    for nonsense in [
        "HTTP/1.1 400 Bad Request\r\n",
        "[]\n",
        "{\"id\":0}\n",
        "{\"id\":0,\"result\":\"1.4\"}\n",
        "{\"id\":0,\"result\":[1,\"1.4\"]}\n",
    ] {
        let server = Server::start(&identity, move |_, out| out.write_all(nonsense.as_bytes()));
        let answer = connect(&server.address(), identity.pem());
        assert_eq!(answer, Err(Refusal::Nonsense), "{nonsense:?}");
    }
}

#[test]
fn survives_messages_that_are_nested_too_deep() {
    let identity = Identity::new();
    let deep = format!("{}{}", "[".repeat(1_000_000), "]".repeat(1_000_000));

    let answer = format!("{{\"id\":0,\"result\":{deep}}}\n");
    let server = Server::start(&identity, move |_, out| out.write_all(answer.as_bytes()));
    let answer = connect(&server.address(), identity.pem());
    assert_eq!(answer, Err(Refusal::Nonsense));

    // In a message nobody asked for, it is skipped like any other.
    let news = format!("{{\"method\":\"news\",\"params\":{deep}}}\n");
    let server = Server::start(&identity, move |request, out| {
        out.write_all(news.as_bytes())?;
        out.write_all(reply(request, &json!(["Scripted 1.0", "1.4"])).as_bytes())
    });
    let name = connect(&server.address(), identity.pem());
    assert_eq!(name, Ok("Scripted 1.0".to_owned()));
}

#[test]
fn says_when_the_server_refuses_protocol_1_4() {
    let identity = Identity::new();
    for refusal in [
        "{\"id\":0,\"error\":{\"code\":1,\"message\":\"unsupported protocol version\"}}\n",
        "{\"id\":null,\"error\":{\"code\":-32600,\"message\":\"invalid request\"}}\n",
        "{\"id\":0,\"result\":[\"Scripted 1.0\",\"1.6\"]}\n",
    ] {
        let server = Server::start(&identity, move |_, out| out.write_all(refusal.as_bytes()));
        let answer = connect(&server.address(), identity.pem());
        assert_eq!(answer, Err(Refusal::Protocol), "{refusal:?}");
    }

    // The protocol tells a server without a version in common to hang up.
    let server = Server::start(&identity, |_, _| Err(io::Error::other("hang up")));
    let answer = connect(&server.address(), identity.pem());
    assert_eq!(answer, Err(Refusal::Protocol));
}

#[test]
fn cuts_the_servers_name_to_40_printable_characters() {
    let identity = Identity::new();
    let long = "x".repeat(41);
    for (sent, shown) in [
        ("Fulcrum 2.1.4", "Fulcrum 2.1.4"),
        ("a\u{0}b\n\u{1b}[31mc\u{202e}d", "ab[31mcd"),
        (&long, &long[..40]),
        ("\u{202e}", "a server without a name"),
    ] {
        let answer = json!([sent, "1.4"]);
        let server = Server::start(&identity, move |request, out| {
            out.write_all(reply(request, &answer).as_bytes())
        });
        let name = connect(&server.address(), identity.pem());
        assert_eq!(name, Ok(shown.to_owned()), "{sent:?}");
    }
}
