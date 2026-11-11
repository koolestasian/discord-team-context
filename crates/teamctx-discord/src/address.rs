//! Where the connector talks to Discord: the real service by default, or one loopback
//! address for testing against a local emulator (ADR 0016).
//!
//! The type holds plain data so `teamctx-discord` stays free of configuration parsing.
//! Its constructor is the one place that enforces the loopback rule, so a bot token can
//! only ever be sent to the real service or to this machine, whatever the caller does.

use std::fmt;
use std::net::IpAddr;

use thiserror::Error;

/// The address could not be accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ApiAddressError {
    /// The host is not `localhost`, an IPv4 address in 127.0.0.0/8 or `::1`.
    #[error("the host must be localhost, a 127.x.x.x address or ::1")]
    NotLoopback,
    /// Port zero cannot be connected to.
    #[error("the port must not be zero")]
    ZeroPort,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Host {
    Localhost,
    Ip(IpAddr),
}

/// A loopback-only Discord API address: host, port and whether it speaks TLS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiAddress {
    host: Host,
    port: u16,
    tls: bool,
}

impl ApiAddress {
    /// Accepts `localhost`, an IPv4 address in 127.0.0.0/8 or `::1` (written without
    /// brackets), and a non-zero port. Nothing else is a valid host, so a bot token cannot
    /// be pointed at another machine.
    ///
    /// # Errors
    ///
    /// [`ApiAddressError`] for any other host or a zero port.
    pub fn new(host: &str, port: u16, tls: bool) -> Result<Self, ApiAddressError> {
        let host = if host == "localhost" {
            Host::Localhost
        } else {
            match host.parse::<IpAddr>() {
                Ok(ip) if ip.is_loopback() => Host::Ip(ip),
                _ => return Err(ApiAddressError::NotLoopback),
            }
        };
        if port == 0 {
            return Err(ApiAddressError::ZeroPort);
        }
        Ok(Self { host, port, tls })
    }

    /// `host:port`, with IPv6 hosts in brackets: the form the REST proxy setting takes.
    #[must_use]
    pub fn authority(&self) -> String {
        match &self.host {
            Host::Localhost => format!("localhost:{}", self.port),
            Host::Ip(IpAddr::V4(ip)) => format!("{ip}:{}", self.port),
            Host::Ip(IpAddr::V6(ip)) => format!("[{ip}]:{}", self.port),
        }
    }

    /// Whether the REST client should use plain HTTP (the address is not `https`).
    #[must_use]
    pub fn use_http(&self) -> bool {
        !self.tls
    }

    /// The gateway base address: `ws://host:port`, or `wss://` when TLS is on.
    #[must_use]
    pub fn gateway_url(&self) -> String {
        let scheme = if self.tls { "wss" } else { "ws" };
        format!("{scheme}://{}", self.authority())
    }
}

impl fmt::Display for ApiAddress {
    /// The address as an HTTP URL, for log lines. It holds no secret.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = if self.tls { "https" } else { "http" };
        write!(f, "{scheme}://{}", self.authority())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_loopback_hosts() {
        for host in [
            "localhost",
            "127.0.0.1",
            "127.0.0.2",
            "127.255.255.254",
            "::1",
        ] {
            assert!(ApiAddress::new(host, 4000, false).is_ok(), "{host}");
        }
        for host in [
            "",
            "0.0.0.0",
            "10.0.0.1",
            "192.168.1.5",
            "172.16.0.1",
            "169.254.1.1",
            "8.8.8.8",
            "::",
            "::ffff:127.0.0.1",
            "fe80::1",
            "discord.com",
            "example.com",
            "localhost.example.com",
            "127.0.0.1.nip.io",
            "LOCALHOST ",
            "localhost.",
            "[::1]",
        ] {
            assert_eq!(
                ApiAddress::new(host, 4000, false),
                Err(ApiAddressError::NotLoopback),
                "{host:?}"
            );
        }
    }

    #[test]
    fn rejects_port_zero() {
        assert_eq!(
            ApiAddress::new("127.0.0.1", 0, false),
            Err(ApiAddressError::ZeroPort)
        );
    }

    #[test]
    fn builds_the_rest_and_gateway_addresses() {
        let plain = ApiAddress::new("127.0.0.1", 4000, false).unwrap();
        assert_eq!(plain.authority(), "127.0.0.1:4000");
        assert!(plain.use_http());
        assert_eq!(plain.gateway_url(), "ws://127.0.0.1:4000");
        assert_eq!(plain.to_string(), "http://127.0.0.1:4000");

        let secure = ApiAddress::new("127.0.0.2", 8443, true).unwrap();
        assert_eq!(secure.authority(), "127.0.0.2:8443");
        assert!(!secure.use_http());
        assert_eq!(secure.gateway_url(), "wss://127.0.0.2:8443");
        assert_eq!(secure.to_string(), "https://127.0.0.2:8443");

        let v6 = ApiAddress::new("::1", 4000, false).unwrap();
        assert_eq!(v6.authority(), "[::1]:4000");
        assert_eq!(v6.gateway_url(), "ws://[::1]:4000");
        assert_eq!(v6.to_string(), "http://[::1]:4000");

        let name = ApiAddress::new("localhost", 4000, false).unwrap();
        assert_eq!(name.authority(), "localhost:4000");
        assert_eq!(name.gateway_url(), "ws://localhost:4000");
    }
}
