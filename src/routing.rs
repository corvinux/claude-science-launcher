//! Local network facts used to pick an SSH route.

use getifaddrs::getifaddrs;
use std::net::IpAddr;

#[derive(Debug, thiserror::Error)]
#[error("failed to enumerate local network interfaces")]
pub struct RoutingError(#[source] std::io::Error);

/// Sorted, de-duplicated IP addresses of all local interfaces.
pub fn local_ip_addresses() -> Result<Vec<IpAddr>, RoutingError> {
    let mut ips = getifaddrs()
        .map_err(RoutingError)?
        .filter_map(|interface| interface.address.ip_addr())
        .collect::<Vec<_>>();
    ips.sort_unstable();
    ips.dedup();
    Ok(ips)
}
