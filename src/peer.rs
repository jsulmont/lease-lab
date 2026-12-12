//! Who sent a write. A receiver does not ask the sender for its name: it takes the address the
//! connection came from and asks the lab's DNS which service owns it. A worker cannot set either,
//! so the name in a receiver's log is evidence about the worker and not a claim by it.

use std::net::IpAddr;

pub struct Writers {
    names: Vec<String>,
}

impl Writers {
    /// The services that may write, from `LAB_WRITERS`: names separated by commas.
    pub fn from_env(default: &str) -> Self {
        let names = crate::config::env_or("LAB_WRITERS", default);
        Self {
            names: names
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
                .collect(),
        }
    }

    /// The service that owns the address now, or none. Every call asks the DNS again: a service
    /// that restarts can come back at another address.
    pub async fn name(&self, peer: IpAddr) -> Option<String> {
        // A listener on `::` reports an IPv4 sender as an IPv4-mapped IPv6 address.
        let peer = peer.to_canonical();
        // Outside the lab network every sender is the loopback address and no name resolves.
        if peer.is_loopback() {
            return None;
        }
        let mut unresolved = Vec::new();
        for name in &self.names {
            match tokio::net::lookup_host((name.as_str(), 0)).await {
                Ok(mut addresses) => {
                    if addresses.any(|address| address.ip().to_canonical() == peer) {
                        return Some(name.clone());
                    }
                }
                Err(_) => unresolved.push(name.as_str()),
            }
        }
        // A stopped service has no address, so a name that does not resolve is ordinary. It is
        // worth a line only when no other name explains the sender: the sender may be that
        // service, and then its write has no writer and no hold applies to it.
        if !unresolved.is_empty() {
            tracing::warn!(%peer, ?unresolved, "the sender has no name, and these names did not resolve");
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn writers(names: &[&str]) -> Writers {
        Writers {
            names: names.iter().map(|name| name.to_string()).collect(),
        }
    }

    #[tokio::test]
    async fn a_loopback_sender_has_no_name() {
        let writers = writers(&["localhost"]);
        assert_eq!(writers.name("127.0.0.1".parse().unwrap()).await, None);
        assert_eq!(
            writers.name("::ffff:127.0.0.1".parse().unwrap()).await,
            None
        );
    }

    #[tokio::test]
    async fn an_address_no_service_owns_has_no_name() {
        assert_eq!(writers(&[]).name("192.0.2.1".parse().unwrap()).await, None);
    }
}
