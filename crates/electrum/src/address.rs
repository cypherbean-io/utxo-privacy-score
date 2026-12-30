//! Which addresses the app connects to (`SPEC.md` 3.2): this computer, private networks and
//! Tailscale.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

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
    (is_accepted(ip) && typed.port() != 0).then(|| SocketAddr::new(ip, typed.port()))
}

fn is_accepted(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || is_shared(ip),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local(),
    }
}

/// 100.64.0.0/10, where Tailscale's addresses are. `Ipv4Addr::is_shared` is not stable yet.
fn is_shared(ip: Ipv4Addr) -> bool {
    matches!(ip.octets(), [100, 64..=127, ..])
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
    fn accepts_both_ends_of_every_private_range() {
        for typed in [
            // Home networks and WireGuard
            "10.0.0.0:1",
            "10.255.255.255:65535",
            "172.16.0.0:50002",
            "172.31.255.255:50002",
            "192.168.0.0:50002",
            "192.168.255.255:50002",
            // The same over IPv6, and Tailscale
            "[fc00::]:50002",
            "[fdff:ffff:ffff:ffff:ffff:ffff:ffff:ffff]:50002",
            // Tailscale
            "100.64.0.0:50002",
            "100.127.255.255:50002",
        ] {
            assert_eq!(parse(typed), Some(typed.parse().unwrap()), "{typed:?}");
        }
    }

    #[test]
    fn reads_a_private_address_written_as_ipv6_as_ipv4() {
        for (typed, meant) in [
            ("[::ffff:192.168.1.10]:50002", "192.168.1.10:50002"),
            ("[::ffff:6440:1]:50002", "100.64.0.1:50002"),
        ] {
            assert_eq!(parse(typed), Some(meant.parse().unwrap()), "{typed:?}");
        }
    }

    #[test]
    fn refuses_the_addresses_just_outside() {
        for typed in [
            "9.255.255.255:50002",
            "11.0.0.0:50002",
            "100.63.255.255:50002",
            "100.128.0.0:50002",
            "126.255.255.255:50002",
            "128.0.0.0:50002",
            "172.15.255.255:50002",
            "172.32.0.0:50002",
            "192.167.255.255:50002",
            "192.169.0.0:50002",
            "[::]:50002",
            "[::2]:50002",
            "[fbff:ffff:ffff:ffff:ffff:ffff:ffff:ffff]:50002",
            "[fe00::]:50002",
        ] {
            assert_eq!(parse(typed), None, "{typed:?}");
        }
    }

    #[test]
    fn refuses_a_public_address_written_as_ipv6() {
        for typed in [
            "[::ffff:8.8.8.8]:50002",
            "[::ffff:808:808]:50002",
            // Older and rarer ways to put 8.8.8.8 in IPv6
            "[::8.8.8.8]:50002",
            "[64:ff9b::8.8.8.8]:50002",
            "[2002:808:808::]:50002",
        ] {
            assert_eq!(parse(typed), None, "{typed:?}");
        }
    }

    #[test]
    fn refuses_everything_else() {
        for typed in [
            // Elsewhere
            "0.0.0.0:50002",
            "8.8.8.8:50002",
            "169.254.1.1:50002",
            "[fe80::1]:50002",
            "[2001:4860:4860::8888]:50002",
            // Names
            "example.com:50002",
            "localhost.example.com:50002",
            "example.com:localhost:50002",
            "https://127.0.0.1:50002",
            // The port
            "127.0.0.1",
            "192.168.1.10",
            "localhost",
            "[::1]",
            "::1:50002",
            "fd00::1:50002",
            "127.0.0.1:",
            "127.0.0.1:0",
            "192.168.1.10:0",
            "localhost:0",
            "127.0.0.1:65536",
            "127.0.0.1:50002:t",
            "",
        ] {
            assert_eq!(parse(typed), None, "{typed:?}");
        }
    }
}
