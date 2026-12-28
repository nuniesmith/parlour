//! T9 (review L3): the private-address guard for server-side fetches
//! of URLs someone else chooses (podcast feeds, episode downloads,
//! chapters and artwork; titles' pictures; the radio directory's
//! stations).
//!
//! The guard is a connector layer on the HTTP client: once a
//! connection is open, it reads the address the socket actually
//! reached and drops the connection, before any request is written,
//! when that address is not a public one. Checking the connected
//! address (rather than the URL's host) covers IP literals, every
//! redirect hop and a name that resolves differently on a second
//! lookup.
//!
//! Live TV sources and guides, and a station given by its address, are
//! not guarded: an admin points them at a tuner on the LAN on purpose.

use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::task::{Context, Poll};

use hyper_util::client::legacy::connect::{Connection, HttpInfo};

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// The error a refused connection carries.
#[derive(Debug, thiserror::Error)]
#[error("refused to fetch from a private address")]
pub struct PrivateAddress;

/// Whether a server-side fetch may reach `addr`: false for loopback,
/// private (RFC 1918), carrier-grade NAT and the tailnet
/// (100.64.0.0/10), link-local, unique-local, multicast, documentation,
/// benchmarking, reserved and unspecified addresses. IPv4 written
/// inside IPv6 (`::ffff:a.b.c.d`) is judged as the IPv4 address.
pub fn is_public(addr: IpAddr) -> bool {
    match addr.to_canonical() {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !(v4.is_unspecified()
                || v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_broadcast()
                || v4.is_documentation()
                || a == 0 // 0.0.0.0/8
                || (a == 100 && (64..128).contains(&b)) // 100.64.0.0/10
                || (a == 192 && b == 0 && c == 0) // 192.0.0.0/24
                || (a == 198 && (18..20).contains(&b)) // 198.18.0.0/15
                || a >= 240) // 240.0.0.0/4
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            !(v6.is_unspecified()
                || v6.is_loopback()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // fc00::/7 unique-local
                || (s[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
                || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
                || (s[0] == 0x0064 && s[1] == 0xff9b) // NAT64
                || (s[0] == 0x2002)) // 6to4 (embeds any IPv4)
        }
    }
}

/// Adds the guard to a client: `builder.connector_layer(GuardLayer)`.
#[derive(Debug, Clone, Copy)]
pub struct GuardLayer;

impl<S> tower::Layer<S> for GuardLayer {
    type Service = Guard<S>;

    fn layer(&self, inner: S) -> Guard<S> {
        Guard(inner)
    }
}

/// The connector with the guard in front of it.
#[derive(Debug, Clone)]
pub struct Guard<S>(S);

impl<S, R> tower::Service<R> for Guard<S>
where
    S: tower::Service<R, Error = BoxError> + Clone + Send + 'static,
    S::Response: Connection + Send + 'static,
    S::Future: Send + 'static,
{
    type Response = S::Response;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<S::Response, BoxError>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), BoxError>> {
        self.0.poll_ready(cx)
    }

    fn call(&mut self, req: R) -> Self::Future {
        let connecting = self.0.call(req);
        Box::pin(async move {
            let conn = connecting.await?;
            let mut extras = http::Extensions::new();
            conn.connected().get_extras(&mut extras);
            // No address to judge (a proxy, or a socket that isn't
            // TCP): refuse rather than guess.
            match extras.get::<HttpInfo>().map(|i| i.remote_addr().ip()) {
                Some(ip) if is_public(ip) => Ok(conn),
                _ => Err(Box::new(PrivateAddress) as BoxError),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn private_and_special_ranges_are_refused() {
        for s in [
            "127.0.0.1",
            "10.1.2.3",
            "172.31.255.255",
            "192.168.1.10",
            "169.254.169.254", // cloud metadata
            "100.64.0.1",      // tailnet / CGNAT, low edge
            "100.127.255.254", // and high edge
            "0.1.2.3",
            "198.18.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fd7a:115c:a1e0::1",
            "fe80::1",
            "::ffff:127.0.0.1", // IPv4-mapped loopback
            "::ffff:192.168.0.1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::",
        ] {
            assert!(!is_public(ip(s)), "{s} must be refused");
        }
    }

    #[test]
    fn public_addresses_pass_including_neighbours_of_private_ranges() {
        for s in [
            "1.1.1.1",
            "100.63.255.255", // just below 100.64/10
            "100.128.0.1",    // just above it
            "172.32.0.1",     // just above 172.16/12
            "11.0.0.1",
            "198.20.0.1",
            "::ffff:8.8.8.8",
            "2606:4700:4700::1111",
        ] {
            assert!(is_public(ip(s)), "{s} must pass");
        }
    }

    /// The guarded client refuses a server on loopback, and the
    /// request never reaches it.
    #[tokio::test]
    async fn guarded_client_refuses_loopback() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let served = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = served.clone();
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                if matches!(sock.read(&mut buf).await, Ok(n) if n > 0) {
                    flag.store(true, std::sync::atomic::Ordering::SeqCst);
                    let _ = sock
                        .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
                        .await;
                }
            }
        });
        let url = format!("http://{addr}/feed.xml");

        let err = crate::podcasts::public_http_client()
            .get(&url)
            .send()
            .await
            .unwrap_err();
        assert!(err.is_connect(), "{err:?}");
        assert!(
            !served.load(std::sync::atomic::Ordering::SeqCst),
            "no request was written"
        );

        // Control: the same server answers the unguarded client.
        let res = crate::podcasts::http_client()
            .get(&url)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert!(served.load(std::sync::atomic::Ordering::SeqCst));
        server.abort();
    }
}
