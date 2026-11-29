//! Explicit TCP routes for native LOCO byte streams. Each route enforces the same
//! destination policy and never falls back to another route.
use crate::connect::{Endpoint, Stage};
use std::{io, net::Ipv4Addr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::watch,
};
/// Direct TCP with system DNS and an exact host/port allowlist.
pub struct DirectTcp {
    allowed: Vec<Endpoint>,
    timeout: Duration,
}

impl DirectTcp {
    /// Validate a finite destination policy and a DNS/connect deadline.
    pub fn new(allowed: Vec<Endpoint>, timeout: Duration) -> io::Result<Self> {
        validate_policy(&allowed, timeout)?;
        Ok(Self { allowed, timeout })
    }

    /// Resolve and connect only after checking the requested host and port.
    /// DNS results follow the host resolver's trust policy. Secure protocol
    /// establishment and peer identity verification are performed by the caller.
    pub async fn dial(
        &self,
        endpoint: Endpoint,
        mut cancel: watch::Receiver<bool>,
    ) -> io::Result<TcpStream> {
        if !self.allowed.contains(&endpoint) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let connect = TcpStream::connect((endpoint.host(), endpoint.port()));
        tokio::select! { biased;
            _ = crate::recovery::cancelled(&mut cancel) => Err(io::ErrorKind::Interrupted.into()),
            result = tokio::time::timeout(self.timeout, connect) => {
                result.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
            }
        }
    }

    /// Follow a destination returned by the authenticated preceding protocol
    /// stage in the tablet connector. Never use this for arbitrary user inputs.
    /// Booking must still use the explicit allowlist. Only public IPv4 addresses
    /// and documented stage ports are permitted; the caller must verify the
    /// pinned GCM key for CHECKIN and the fixed TLS name for LOGINLIST.
    pub async fn dial_assigned_tablet(
        &self,
        stage: Stage,
        endpoint: Endpoint,
        mut cancel: watch::Receiver<bool>,
    ) -> io::Result<TcpStream> {
        if !assigned_tablet_port(stage, endpoint.port()) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let operation = async {
            let addresses: Vec<_> = tokio::net::lookup_host((endpoint.host(), endpoint.port()))
                .await?
                .take(17)
                .collect();
            if addresses.is_empty()
                || addresses.len() > 16
                || addresses.iter().any(|address| {
                    !matches!(address.ip(), std::net::IpAddr::V4(ip) if public_ipv4(ip))
                })
            {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            // Use the resolved, checked addresses directly, without re-resolving.
            TcpStream::connect(addresses.as_slice()).await
        };
        tokio::select! { biased;
            _ = crate::recovery::cancelled(&mut cancel) => Err(io::ErrorKind::Interrupted.into()),
            result = tokio::time::timeout(self.timeout, operation) => {
                result.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
            }
        }
    }
}

fn assigned_tablet_port(stage: Stage, port: u16) -> bool {
    match stage {
        Stage::Booking => false,
        Stage::Checkin => matches!(port, 443 | 995),
        Stage::Login => port == 10009,
    }
}

fn public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !matches!(
        (a, b, c),
        (0 | 10 | 127 | 224..=255, _, _)
            | (100, 64..=127, _)
            | (169, 254, _)
            | (172, 16..=31, _)
            | (192, 0, 0 | 2)
            | (192, 88, 99)
            | (192, 168, _)
            | (198, 18 | 19, _)
            | (198, 51, 100)
            | (203, 0, 113)
    )
}

fn validate_policy(allowed: &[Endpoint], timeout: Duration) -> io::Result<()> {
    if allowed.is_empty()
        || allowed.len() > 128
        || timeout.is_zero()
        || timeout > Duration::from_secs(60)
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

/// Explicitly configured TCP proxy and exact allowed destination pairs.
/// Use the managed TCP forwarding proxy when required by environment policy.
pub struct ConnectProxy {
    host: String,
    port: u16,
    allowed: Vec<Endpoint>,
    timeout: Duration,
}
impl ConnectProxy {
    /// Validate a finite allowlist and timeout. Proxy credentials are not accepted.
    pub fn new(
        host: String,
        port: u16,
        allowed: Vec<Endpoint>,
        timeout: Duration,
    ) -> io::Result<Self> {
        Endpoint::new(&host, port).map_err(|_| io::ErrorKind::InvalidInput)?;
        validate_policy(&allowed, timeout)?;
        Ok(Self {
            host,
            port,
            allowed,
            timeout,
        })
    }
    /// Open only an approved destination through CONNECT. Read the bounded proxy
    /// header without over-reading bytes belonging to the tunneled LOCO stream.
    pub async fn dial(
        &self,
        endpoint: Endpoint,
        mut cancel: watch::Receiver<bool>,
    ) -> io::Result<TcpStream> {
        if !self.allowed.contains(&endpoint) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let operation = async {
            let mut socket = TcpStream::connect((self.host.as_str(), self.port)).await?;
            let host = if endpoint.host().contains(':') {
                format!("[{}]", endpoint.host())
            } else {
                endpoint.host().to_owned()
            };
            let target = format!("{host}:{}", endpoint.port());
            socket
                .write_all(
                    format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n").as_bytes(),
                )
                .await?;
            socket.flush().await?;
            let mut header = Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                if header.len() >= 8192 {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                header.push(socket.read_u8().await?);
            }
            let first = header
                .split(|b| *b == b'\n')
                .next()
                .ok_or(io::ErrorKind::InvalidData)?;
            let line = std::str::from_utf8(first).map_err(|_| io::ErrorKind::InvalidData)?;
            let mut parts = line.split_whitespace();
            if !matches!(parts.next(), Some("HTTP/1.1" | "HTTP/1.0")) || parts.next() != Some("200")
            {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(socket)
        };
        tokio::select! {biased;
            _=crate::recovery::cancelled(&mut cancel)=>Err(io::ErrorKind::Interrupted.into()),
            result=tokio::time::timeout(self.timeout,operation)=>result.unwrap_or_else(|_|Err(io::ErrorKind::TimedOut.into())),
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assigned_tablet_routes_are_stage_and_public_address_bounded() {
        assert!(!assigned_tablet_port(Stage::Booking, 443));
        assert!(assigned_tablet_port(Stage::Checkin, 995));
        assert!(assigned_tablet_port(Stage::Checkin, 443));
        assert!(assigned_tablet_port(Stage::Login, 10009));
        assert!(!assigned_tablet_port(Stage::Login, 995));
        assert!(!assigned_tablet_port(Stage::Checkin, 10009));
        for address in [
            "0.0.0.0",
            "10.0.0.23",
            "100.100.100.200",
            "127.0.0.1",
            "169.254.169.254",
            "172.18.0.1",
            "192.168.0.1",
            "198.18.0.1",
            "203.0.113.1",
            "224.0.0.1",
            "255.255.255.255",
        ] {
            assert!(!public_ipv4(address.parse().unwrap()), "{address}");
        }
        assert!(public_ipv4("8.8.8.8".parse().unwrap()));
    }

    #[tokio::test]
    async fn assigned_tablet_dial_refuses_private_ip_before_opening() {
        let route = DirectTcp::new(
            vec![Endpoint::new("booking-loco.kakao.com", 443).unwrap()],
            Duration::from_secs(1),
        )
        .unwrap();
        let (_stop, cancel) = watch::channel(false);
        for (stage, host, port) in [
            (Stage::Login, "127.0.0.1", 10009),
            (Stage::Login, "169.254.169.254", 10009),
            (Stage::Checkin, "10.0.0.23", 995),
            (Stage::Login, "::1", 10009),
            (Stage::Login, "8.8.8.8", 443),
        ] {
            let error = route
                .dial_assigned_tablet(stage, Endpoint::new(host, port).unwrap(), cancel.clone())
                .await
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        }
    }
}
