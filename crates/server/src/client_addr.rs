//! The client's address, and the network it is on (T19, D59).
//!
//! Behind a reverse proxy, every request's socket peer is the proxy.
//! An admin lists the proxies Parlour may believe, in
//! `PARLOUR_TRUSTED_PROXIES`. For a request whose peer is on that list,
//! the client's address is the rightmost `X-Forwarded-For` address that
//! isn't itself a listed proxy. Anyone else's forwarded headers are
//! ignored, so a client can't choose its own address. With an empty
//! list the peer is the client, as it was before T19.
//!
//! That one address feeds the login limiter, `sessions.ip`, the
//! Activity IP and Now Playing (all through [`crate::auth::ClientIp`]),
//! and the network kind, which the server decides from it rather than
//! from anything the client says.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use axum::http::HeaderMap;
use ipnet::IpNet;
use parlour_core::NetworkKind;

/// The proxies whose `X-Forwarded-For` Parlour believes
/// (`PARLOUR_TRUSTED_PROXIES`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedProxies(Vec<IpNet>);

/// Why a trusted-proxy list was refused: the entry, and what is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadProxyEntry {
    pub entry: String,
    pub reason: &'static str,
}

impl TrustedProxies {
    /// Parse addresses and CIDR ranges separated by commas or spaces,
    /// such as `192.168.1.10, 172.18.0.0/16, fd00::/8`. A bare address
    /// is a range of one. A `/0` range is refused: it would believe
    /// every client's own header, the option D59 turned down.
    pub fn parse(list: &str) -> Result<Self, BadProxyEntry> {
        let mut nets = Vec::new();
        for entry in list
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|e| !e.is_empty())
        {
            let net = match entry.parse::<IpNet>() {
                Ok(net) => net.trunc(),
                Err(_) => match entry.parse::<IpAddr>() {
                    Ok(addr) => IpNet::from(addr.to_canonical()),
                    Err(_) => {
                        return Err(BadProxyEntry {
                            entry: entry.to_string(),
                            reason: "not an IP address or a CIDR range",
                        })
                    }
                },
            };
            if net.prefix_len() == 0 {
                return Err(BadProxyEntry {
                    entry: entry.to_string(),
                    reason: "a /0 range would trust every client's own X-Forwarded-For",
                });
            }
            nets.push(net);
        }
        Ok(Self(nets))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether `addr` is a listed proxy. An IPv4 address written as
    /// IPv6 (`::ffff:a.b.c.d`, as a dual-stack socket reports it) counts
    /// as the IPv4 address.
    pub fn contains(&self, addr: IpAddr) -> bool {
        let addr = addr.to_canonical();
        self.0.iter().any(|net| net.contains(&addr))
    }
}

/// The client's address for a request from `peer`: the peer itself,
/// unless the peer is a trusted proxy. Then it is the rightmost
/// `X-Forwarded-For` address that isn't a trusted proxy, reading every
/// `X-Forwarded-For` line in order as one list.
///
/// A hop that can't be read as an address ends the walk, and the
/// nearest trusted hop to its right is the answer: a proxy never
/// writes such a hop, so anything left of it can't be believed. With
/// no untrusted hop at all (a request made on the proxy's own
/// network), the leftmost trusted hop is the answer.
pub fn client_address(peer: IpAddr, headers: &HeaderMap, trusted: &TrustedProxies) -> IpAddr {
    walk(peer, headers, trusted).0
}

fn walk(peer: IpAddr, headers: &HeaderMap, trusted: &TrustedProxies) -> (IpAddr, bool) {
    let mut client = peer.to_canonical();
    if !trusted.contains(client) {
        return (client, false);
    }
    let lines: Vec<_> = headers.get_all("x-forwarded-for").iter().collect();
    for line in lines.into_iter().rev() {
        let Ok(line) = line.to_str() else {
            return (client, true);
        };
        for hop in line.rsplit(',') {
            match parse_hop(hop.trim()) {
                Some(addr) if trusted.contains(addr) => client = addr,
                Some(addr) => return (addr, false),
                None => return (client, true),
            }
        }
    }
    (client, false)
}

/// T6, R4: whether [`client_address`]'s walk stopped at a hop it
/// couldn't read before it reached the client. Such a request's address
/// is only the nearest proxy's, so the uplink budget counts it as
/// remote, whatever that address is.
pub fn hop_unreadable(peer: IpAddr, headers: &HeaderMap, trusted: &TrustedProxies) -> bool {
    walk(peer, headers, trusted).1
}

/// One `X-Forwarded-For` hop: a bare address, or one with a port as
/// some proxies write it (`203.0.113.7:51234`, `[2001:db8::1]:443`), or
/// a bracketed IPv6 address.
fn parse_hop(hop: &str) -> Option<IpAddr> {
    let addr = hop
        .parse::<IpAddr>()
        .ok()
        .or_else(|| hop.parse::<SocketAddr>().ok().map(|s| s.ip()))
        .or_else(|| {
            hop.strip_prefix('[')
                .and_then(|h| h.strip_suffix(']'))
                .and_then(|h| h.parse::<IpAddr>().ok())
        })?;
    Some(addr.to_canonical())
}

/// The network a client at `addr` is on.
///
/// - **Tailnet:** Tailscale's ranges, `100.64.0.0/10` and
///   `fd7a:115c:a1e0::/48`. These come first, because the IPv6 range is
///   inside the unique-local block.
/// - **LAN:** private IPv4 (`10/8`, `172.16/12`, `192.168/16`),
///   loopback, link-local, and IPv6 unique-local (`fc00::/7`).
/// - **Public:** everything else.
///
/// A tailnet address doesn't say whether the device is at home:
/// Tailscale connects two devices on the same LAN directly and still
/// gives them 100.x addresses.
pub fn network_kind(addr: IpAddr) -> NetworkKind {
    match addr.to_canonical() {
        IpAddr::V4(v4) => {
            // 100.64.0.0/10: the top ten bits.
            let tailnet = (u32::from(v4) >> 22) == (u32::from(Ipv4Addr::new(100, 64, 0, 0)) >> 22);
            if tailnet {
                NetworkKind::Tailnet
            } else if v4.is_private() || v4.is_loopback() || v4.is_link_local() {
                NetworkKind::Lan
            } else {
                NetworkKind::Public
            }
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            let tailnet = s[0] == 0xfd7a && s[1] == 0x115c && s[2] == 0xa1e0;
            let unique_local = (s[0] & 0xfe00) == 0xfc00; // fc00::/7
            let link_local = (s[0] & 0xffc0) == 0xfe80; // fe80::/10
            if tailnet {
                NetworkKind::Tailnet
            } else if v6.is_loopback() || unique_local || link_local {
                NetworkKind::Lan
            } else {
                NetworkKind::Public
            }
        }
    }
}

/// The network for a request whose client address is `addr`. Without
/// one (a server started without connect-info, as some tests are), LAN,
/// which is what every client claimed before T19.
pub fn network_of(addr: Option<IpAddr>) -> NetworkKind {
    addr.map(network_kind).unwrap_or(NetworkKind::Lan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn ip(s: &str) -> IpAddr {
        s.parse().expect("test address")
    }

    fn proxies(list: &str) -> TrustedProxies {
        TrustedProxies::parse(list).expect("test proxy list")
    }

    fn xff(lines: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for line in lines {
            headers.append("x-forwarded-for", HeaderValue::from_str(line).unwrap());
        }
        headers
    }

    /// R4: an unreadable hop before the client is reported; a readable
    /// walk, or a peer that isn't a proxy, is not.
    #[test]
    fn an_unreadable_hop_is_reported() {
        let list = proxies("10.0.0.2");
        let proxy = ip("10.0.0.2");
        assert!(hop_unreadable(
            proxy,
            &xff(&["203.0.113.7, garbage"]),
            &list
        ));
        assert!(!hop_unreadable(
            proxy,
            &xff(&["garbage, 203.0.113.7"]),
            &list
        ));
        assert!(!hop_unreadable(proxy, &xff(&["10.0.0.2"]), &list));
        assert!(!hop_unreadable(
            ip("192.168.1.5"),
            &xff(&["garbage"]),
            &list
        ));
    }

    #[test]
    fn the_list_takes_addresses_and_ranges_and_refuses_the_rest() {
        let list = proxies(" 192.168.1.10, 172.18.0.0/16\tfd00::1 2001:db8::/32,,");
        assert_eq!(list.len(), 4);
        assert!(list.contains(ip("192.168.1.10")));
        assert!(!list.contains(ip("192.168.1.11")));
        assert!(list.contains(ip("172.18.200.3")));
        assert!(list.contains(ip("fd00::1")));
        assert!(list.contains(ip("2001:db8:1::5")));
        // A dual-stack socket reports an IPv4 peer as ::ffff:a.b.c.d.
        assert!(list.contains(ip("::ffff:192.168.1.10")));
        // A range written with host bits set still means its network.
        assert!(proxies("10.1.2.3/8").contains(ip("10.200.0.1")));

        assert!(TrustedProxies::parse("").unwrap().is_empty());
        assert!(TrustedProxies::parse("  ").unwrap().is_empty());
        for (bad, why) in [
            ("princess", "not an IP address or a CIDR range"),
            ("192.168.1.300", "not an IP address or a CIDR range"),
            ("10.0.0.0/33", "not an IP address or a CIDR range"),
            (
                "0.0.0.0/0",
                "a /0 range would trust every client's own X-Forwarded-For",
            ),
            (
                "::/0",
                "a /0 range would trust every client's own X-Forwarded-For",
            ),
        ] {
            let err = TrustedProxies::parse(&format!("192.168.1.10, {bad}")).unwrap_err();
            assert_eq!(err.entry, bad);
            assert_eq!(err.reason, why, "{bad}");
        }
    }

    #[test]
    fn an_unlisted_peer_is_the_client_whatever_it_forwards() {
        let headers = xff(&["198.51.100.9"]);
        // No list at all: today's behaviour.
        assert_eq!(
            client_address(ip("192.168.1.50"), &headers, &TrustedProxies::default()),
            ip("192.168.1.50")
        );
        // A list that doesn't hold this peer: the spoofed header is ignored.
        assert_eq!(
            client_address(ip("203.0.113.7"), &headers, &proxies("192.168.1.10")),
            ip("203.0.113.7")
        );
    }

    #[test]
    fn a_listed_peer_forwards_the_rightmost_address_that_isnt_a_proxy() {
        let list = proxies("192.168.1.10, 10.9.0.0/24");
        let peer = ip("192.168.1.10");
        let cases: &[(&[&str], &str)] = &[
            // One proxy: its only hop.
            (&["203.0.113.7"], "203.0.113.7"),
            // The client sent its own header; the proxy appended the
            // real address, which is the one believed.
            (&["198.51.100.9, 203.0.113.7"], "203.0.113.7"),
            // Two proxies: the inner one's hop is skipped.
            (&["203.0.113.7, 10.9.0.4"], "203.0.113.7"),
            (&["198.51.100.9, 203.0.113.7, 10.9.0.4"], "203.0.113.7"),
            // Several header lines read as one list, in order.
            (&["198.51.100.9", "203.0.113.7, 10.9.0.4"], "203.0.113.7"),
            // Ports and brackets, as some proxies write hops.
            (&["203.0.113.7:51234"], "203.0.113.7"),
            (&["[2001:db8::7]:443"], "2001:db8::7"),
            (&["[2001:db8::7]"], "2001:db8::7"),
            (&["::ffff:203.0.113.7"], "203.0.113.7"),
            // Garbage ends the walk at the nearest trusted hop.
            (&["203.0.113.7, unknown, 10.9.0.4"], "10.9.0.4"),
            (&["203.0.113.7, unknown"], "192.168.1.10"),
            (&["203.0.113.7,"], "192.168.1.10"),
            (&[""], "192.168.1.10"),
            // Only proxies: the leftmost trusted hop.
            (&["10.9.0.5, 10.9.0.4"], "10.9.0.5"),
            // No header: the proxy itself (a request made on its host).
            (&[], "192.168.1.10"),
        ];
        for (lines, want) in cases {
            assert_eq!(
                client_address(peer, &xff(lines), &list),
                ip(want),
                "X-Forwarded-For {lines:?}"
            );
        }
        // The peer written as IPv6 by a dual-stack socket is still listed.
        assert_eq!(
            client_address(ip("::ffff:192.168.1.10"), &xff(&["203.0.113.7"]), &list),
            ip("203.0.113.7")
        );
    }

    #[test]
    fn a_header_line_that_isnt_text_ends_the_walk() {
        let list = proxies("192.168.1.10");
        let mut headers = xff(&["198.51.100.9"]);
        headers.append(
            "x-forwarded-for",
            HeaderValue::from_bytes(b"203.0.113.\xff").unwrap(),
        );
        assert_eq!(
            client_address(ip("192.168.1.10"), &headers, &list),
            ip("192.168.1.10")
        );
    }

    #[test]
    fn addresses_map_to_their_network() {
        use NetworkKind::{Lan, Public, Tailnet};
        for (addr, want) in [
            ("192.168.1.20", Lan),
            ("10.0.0.5", Lan),
            ("172.16.0.1", Lan),
            ("172.31.255.254", Lan),
            ("127.0.0.1", Lan),
            ("169.254.10.1", Lan),
            ("::1", Lan),
            ("fd12:3456::1", Lan),
            ("fe80::1", Lan),
            ("::ffff:192.168.1.20", Lan),
            ("100.64.0.1", Tailnet),
            ("100.101.102.103", Tailnet),
            ("100.127.255.254", Tailnet),
            ("fd7a:115c:a1e0::1", Tailnet),
            ("fd7a:115c:a1e0:ab12::42", Tailnet),
            ("172.32.0.1", Public),
            ("100.128.0.1", Public),
            ("100.63.255.255", Public),
            ("203.0.113.7", Public),
            ("8.8.8.8", Public),
            ("2001:db8::7", Public),
            ("2606:4700::1111", Public),
            ("fd7a:115c:a1e1::1", Lan),
        ] {
            assert_eq!(network_kind(ip(addr)), want, "{addr}");
        }
        assert_eq!(network_of(None), Lan);
        assert_eq!(network_of(Some(ip("203.0.113.7"))), Public);
    }
}
