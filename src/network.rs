//! Addresses of this computer on the local network.

use std::net::{IpAddr, Ipv4Addr};

#[derive(Clone, PartialEq)]
pub struct Address {
    pub iface: String,
    pub url: String,
}

/// Lists this computer's local network IPv4 addresses, most likely one first.
pub fn lan_addresses(port: u16) -> Vec<Address> {
    let mut list: Vec<(i32, String, Ipv4Addr)> = local_ip_address::list_afinet_netifas()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, ip)| match ip {
            IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local() && !v4.is_unspecified() => {
                Some((score(&name, v4), name, v4))
            }
            _ => None,
        })
        .collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list.dedup_by(|a, b| a.2 == b.2);
    list.into_iter()
        .map(|(_, iface, ip)| Address { iface, url: format!("http://{ip}:{port}") })
        .collect()
}

/// Ranks an interface: private LAN ranges first, virtual adapters and VPNs last.
fn score(name: &str, ip: Ipv4Addr) -> i32 {
    let mut s = match ip.octets() {
        [192, 168, ..] => 30,
        [10, ..] => 20,
        [172, b, ..] if (16..=31).contains(&b) => 10,
        _ => 0,
    };
    let n = name.to_lowercase();
    const VIRTUAL: [&str; 11] = [
        "vethernet", "wsl", "hyper-v", "virtual", "vmware", "vbox", "nord", "vpn", "tailscale", "zerotier", "docker",
    ];
    // Names Linux gives to bridges, containers, virtual machines and VPNs.
    const VIRTUAL_PREFIX: [&str; 9] = ["br-", "virbr", "veth", "tun", "tap", "wg", "lxc", "lxd", "podman"];
    if VIRTUAL.iter().any(|v| n.contains(v)) || VIRTUAL_PREFIX.iter().any(|v| n.starts_with(v)) {
        s -= 100;
    }
    if n.contains("wi-fi") || n.contains("wifi") || n.contains("wlan") || n.contains("ethernet") || is_linux_lan(&n) {
        s += 5;
    }
    s
}

/// Cable and Wi-Fi names on Linux: eth0, enp3s0, eno1, wlp2s0...
fn is_linux_lan(name: &str) -> bool {
    ["eth", "en", "wl"].iter().any(|p| name.starts_with(p)) && name.ends_with(|c: char| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_adapters_come_first() {
        let lan = score("enp3s0", Ipv4Addr::new(10, 0, 0, 5));
        for (name, ip) in [
            ("docker0", [172, 17, 0, 1]),
            ("br-1a2b3c", [172, 18, 0, 1]),
            ("virbr0", [192, 168, 122, 1]),
            ("tun0", [10, 8, 0, 2]),
        ] {
            assert!(score(name, ip.into()) < lan, "{name}");
        }
    }
}
