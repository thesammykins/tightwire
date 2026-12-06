//! Which network adapter the Windows tray listens on (SPEC §10), for a PC
//! reached over both a LAN and a direct cable. The policy is
//! platform-independent so it is unit-tested anywhere; only `list` asks
//! Windows.
//!
//! Policy, matching the Mac's interface pin: with no choice the receiver
//! listens on every adapter. With a choice it binds the receiver and pairing
//! to that adapter's IPv4 address only, and while the adapter is down or has
//! no address it does not listen at all. It never falls back to another
//! adapter, so the stream cannot quietly move to Wi-Fi.

use std::net::Ipv4Addr;

/// An adapter that is up and has an IPv4 address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adapter {
    /// Windows' adapter GUID ("{…}"), stable across reboots and renames.
    pub id: String,
    /// The name in Network Connections ("Ethernet 5").
    pub name: String,
    pub ipv4: Ipv4Addr,
    pub prefix_len: u8,
}

impl Adapter {
    /// The subnet-directed broadcast address, so pairing beacons leave by
    /// this adapter only.
    pub fn broadcast(&self) -> Ipv4Addr {
        let host_bits = 32 - u32::from(self.prefix_len.min(32));
        let mask = u32::MAX.checked_shl(host_bits).unwrap_or(0);
        Ipv4Addr::from(u32::from(self.ipv4) | !mask)
    }

    pub fn menu_label(&self) -> String {
        format!("{} ({})", self.name, self.ipv4)
    }
}

/// The adapter the user picked, saved in tray.conf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterChoice {
    pub id: String,
    pub name: String,
}

impl AdapterChoice {
    pub fn of(a: &Adapter) -> Self {
        Self {
            id: a.id.clone(),
            name: a.name.clone(),
        }
    }
}

/// Where the receiver and pairing listen right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listen {
    /// No choice: every adapter.
    Any,
    /// The chosen adapter, which is up with this address.
    On(Adapter),
    /// The chosen adapter is down, unplugged or has no IPv4 address.
    Waiting { name: String },
}

impl Listen {
    pub fn bind_ip(&self) -> Option<Ipv4Addr> {
        match self {
            Listen::Any => Some(Ipv4Addr::UNSPECIFIED),
            Listen::On(a) => Some(a.ipv4),
            Listen::Waiting { .. } => None,
        }
    }

    pub fn beacon_to(&self) -> Option<Ipv4Addr> {
        match self {
            Listen::Any => Some(Ipv4Addr::BROADCAST),
            Listen::On(a) => Some(a.broadcast()),
            Listen::Waiting { .. } => None,
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Listen::Any => "all network adapters".into(),
            Listen::On(a) => format!("{} only ({})", a.name, a.ipv4),
            Listen::Waiting { name } => format!("{name} only, which has no IPv4 address"),
        }
    }
}

/// The adapter by id; failing that, a unique exact-name match (a USB
/// adapter plugged into another port can get a new id but keeps its name).
pub fn plan(choice: Option<&AdapterChoice>, adapters: &[Adapter]) -> Listen {
    let Some(c) = choice else {
        return Listen::Any;
    };
    if let Some(a) = adapters.iter().find(|a| a.id == c.id) {
        return Listen::On(a.clone());
    }
    let mut named = adapters.iter().filter(|a| a.name == c.name);
    match (named.next(), named.next()) {
        (Some(a), None) => Listen::On(a.clone()),
        _ => Listen::Waiting {
            name: c.name.clone(),
        },
    }
}

/// Adapters that are up with an IPv4 address, loopback excluded. An
/// adapter's self-assigned (169.254) address is used only when it has no
/// other.
#[cfg(windows)]
pub fn list() -> Result<Vec<Adapter>, String> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
        GetAdaptersAddresses, IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    const ERROR_BUFFER_OVERFLOW: u32 = 111;
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    // u64 words keep the list 8-byte aligned, as the structs need.
    let mut buf: Vec<u64> = vec![0; 2048];
    let mut size = (buf.len() * 8) as u32;
    let mut rc = 0;
    for _ in 0..3 {
        // SAFETY: buf is writable for `size` bytes and suitably aligned.
        rc = unsafe {
            GetAdaptersAddresses(
                AF_INET.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr().cast()),
                &mut size,
            )
        };
        if rc != ERROR_BUFFER_OVERFLOW {
            break;
        }
        buf = vec![0; (size as usize).div_ceil(8)];
    }
    if rc != 0 {
        return Err(format!("GetAdaptersAddresses failed (error {rc})"));
    }
    let mut out = vec![];
    let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    // SAFETY: walks the linked list Windows wrote into `buf`, which outlives it.
    unsafe {
        while let Some(a) = p.as_ref() {
            p = a.Next;
            if a.OperStatus != IfOperStatusUp || a.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            let mut best: Option<(Ipv4Addr, u8)> = None;
            let mut u = a.FirstUnicastAddress;
            while let Some(ua) = u.as_ref() {
                u = ua.Next;
                let sa = ua.Address.lpSockaddr;
                if sa.is_null() || (*sa).sa_family != AF_INET {
                    continue;
                }
                let sin = &*(sa as *const SOCKADDR_IN);
                let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.S_un.S_addr));
                if best.is_none_or(|(b, _)| b.is_link_local() && !ip.is_link_local()) {
                    best = Some((ip, ua.OnLinkPrefixLength));
                }
            }
            let Some((ipv4, prefix_len)) = best else {
                continue;
            };
            out.push(Adapter {
                id: a.AdapterName.to_string().unwrap_or_default(),
                name: a.FriendlyName.to_string().unwrap_or_default(),
                ipv4,
                prefix_len,
            });
        }
    }
    Ok(out)
}
