use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs, UdpSocket};

fn usable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.is_multicast()
                && !ip.is_broadcast()
                && !ip.is_link_local()
        }
        IpAddr::V6(ip) => {
            !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.is_multicast()
                && (ip.segments()[0] & 0xffc0) != 0xfe80
        }
    }
}

/// UDP connect only asks the OS which local interface would route to a destination.
/// No packet is sent.
fn route_address(target: &str) -> Option<IpAddr> {
    let target: std::net::SocketAddr = target.parse().ok()?;
    let bind = if target.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let socket = UdpSocket::bind(bind).ok()?;
    socket.connect(target).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    usable(ip).then_some(ip)
}

pub fn local_address() -> String {
    // Prefer the default route, then networks without internet access.
    for target in [
        "192.0.2.1:9",
        "192.168.0.1:9",
        "10.0.0.1:9",
        "172.16.0.1:9",
        "224.0.0.251:5353",
    ] {
        if let Some(ip) = route_address(target) {
            return ip.to_string();
        }
    }

    let hostname = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|name| !name.trim().is_empty())
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok());
    if let Some(hostname) = hostname {
        if let Ok(addresses) = (hostname.trim(), 0).to_socket_addrs() {
            let addresses: Vec<_> = addresses.map(|a| a.ip()).filter(|ip| usable(*ip)).collect();
            if let Some(ip) = addresses
                .iter()
                .find(|ip| ip.is_ipv4())
                .or_else(|| addresses.first())
            {
                return url_host(*ip);
            }
        }
    }
    "127.0.0.1".into()
}

fn url_host(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => format!("[{ip}]"),
    }
}

pub fn environment_host() -> Option<String> {
    std::env::var("TABLESIDE_ADVERTISE_HOST")
        .ok()
        .map(|host| host.trim().to_string())
        .filter(|host| !host.is_empty())
}

/// Validate a public hostname or IP address and return its URL form.
/// An empty value restores automatic address selection.
pub fn normalize_public_host(raw: &str) -> Result<String, String> {
    let value = raw.trim();
    if value.is_empty() {
        return Ok(String::new());
    }
    let error =
        || "Enter a hostname or IP address, such as play.example.com or 203.0.113.10.".to_string();
    let bare = value
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .unwrap_or(value);
    if let Ok(ip) = bare.parse::<IpAddr>() {
        if ip.is_unspecified() || ip.is_multicast() || ip == IpAddr::V4(Ipv4Addr::BROADCAST) {
            return Err(error());
        }
        return Ok(url_host(ip));
    }
    if value
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || "/\\:@?#%[]".contains(c))
    {
        return Err(error());
    }
    let host = match url::Host::parse(value).map_err(|_| error())? {
        url::Host::Domain(domain) => domain,
        url::Host::Ipv4(ip) => {
            if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() {
                return Err(error());
            }
            return Ok(ip.to_string());
        }
        url::Host::Ipv6(_) => return Err(error()),
    };
    let name = host.strip_suffix('.').unwrap_or(&host);
    if name.is_empty() || name.len() > 253 {
        return Err(error());
    }
    for label in name.split('.') {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(error());
        }
    }
    Ok(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_public_hosts() {
        assert_eq!(
            normalize_public_host("  Play.Example.com ").unwrap(),
            "play.example.com"
        );
        assert_eq!(
            normalize_public_host("203.0.113.10").unwrap(),
            "203.0.113.10"
        );
        assert_eq!(
            normalize_public_host("2001:db8::1").unwrap(),
            "[2001:db8::1]"
        );
        assert_eq!(
            normalize_public_host("[2001:db8::1]").unwrap(),
            "[2001:db8::1]"
        );
        assert_eq!(normalize_public_host("").unwrap(), "");
        for bad in [
            "https://play.example.com",
            "play.example.com/path",
            "play.example.com:443",
            "user@example.com",
            "two hosts",
            "0.0.0.0",
            "::",
            "-bad.example",
            "bad..example",
        ] {
            assert!(normalize_public_host(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn excludes_unreachable_addresses() {
        assert!(!usable("127.0.0.1".parse().unwrap()));
        assert!(!usable("127.0.1.1".parse().unwrap()));
        assert!(!usable("0.0.0.0".parse().unwrap()));
        assert!(!usable("169.254.1.1".parse().unwrap()));
        assert!(usable("192.168.1.20".parse().unwrap()));
    }
}
