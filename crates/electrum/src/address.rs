//! Which addresses the app connects to (`SPEC.md` 3.2). Slice S1 accepts this computer only.

use std::net::SocketAddr;

/// Reads `IP:port`. `None` for anything the app must not connect to. Never looks up a name.
pub(crate) fn parse(text: &str) -> Option<SocketAddr> {
    let text = text.trim();
    let typed: SocketAddr = match text.rsplit_once(':') {
        Some((host, port)) if host.eq_ignore_ascii_case("localhost") => {
            format!("127.0.0.1:{port}").parse().ok()?
        }
        _ => text.parse().ok()?,
    };
    // `::ffff:8.8.8.8` is 8.8.8.8, and is judged as that.
    let ip = typed.ip().to_canonical();
    (ip.is_loopback() && typed.port() != 0).then(|| SocketAddr::new(ip, typed.port()))
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn accepts_this_computer() {
        for (typed, meant) in [
            ("127.0.0.0:1", "127.0.0.0:1"),
            ("127.0.0.1:50002", "127.0.0.1:50002"),
            ("127.255.255.255:65535", "127.255.255.255:65535"),
            ("[::1]:50002", "[::1]:50002"),
            ("[::ffff:127.0.0.1]:50002", "127.0.0.1:50002"),
            ("localhost:50002", "127.0.0.1:50002"),
            ("LocalHost:50002", "127.0.0.1:50002"),
            (" 127.0.0.1:50002\n", "127.0.0.1:50002"),
        ] {
            assert_eq!(parse(typed), Some(meant.parse().unwrap()), "{typed:?}");
        }
    }

    #[test]
    fn refuses_everything_else() {
        for typed in [
            // Just outside
            "126.255.255.255:50002",
            "128.0.0.0:50002",
            "[::]:50002",
            "[::2]:50002",
            // Elsewhere
            "0.0.0.0:50002",
            "8.8.8.8:50002",
            "[::ffff:8.8.8.8]:50002",
            "169.254.1.1:50002",
            "[fe80::1]:50002",
            // Names
            "example.com:50002",
            "localhost.example.com:50002",
            "example.com:localhost:50002",
            "https://127.0.0.1:50002",
            // The port
            "127.0.0.1",
            "localhost",
            "[::1]",
            "::1:50002",
            "127.0.0.1:",
            "127.0.0.1:0",
            "localhost:0",
            "127.0.0.1:65536",
            "127.0.0.1:50002:t",
            "",
        ] {
            assert_eq!(parse(typed), None, "{typed:?}");
        }
    }
}
