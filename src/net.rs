use crate::virtio::Nic;
use alloc::vec;
use smoltcp::{
    iface::{Config, Interface, SocketHandle, SocketSet},
    socket::{dhcpv4, dns, tcp},
    time::Instant,
    wire::{DnsQueryType, EthernetAddress, IpAddress, IpCidr, Ipv4Address},
};
use spin::Mutex;

struct Network {
    dev: Nic,
    iface: Interface,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    resolver: SocketHandle,
    port: u16,
    active: usize,
    up: bool,
    dns_server: Option<Ipv4Address>,
}
static NET: Mutex<Option<Network>> = Mutex::new(None);
pub fn init() {
    let Some(mut dev) = Nic::probe() else { return };
    let mut config = Config::new(EthernetAddress(dev.mac).into());
    let mut entropy = [0u8; 8];
    if crate::virtio::random(&mut entropy).is_none() {
        log!("MewNet: RNG unavailable");
        return;
    }
    config.random_seed = u64::from_ne_bytes(entropy);
    let iface = Interface::new(config, &mut dev, Instant::ZERO);
    let mut sockets = SocketSet::new(vec![]);
    let dhcp = sockets.add(dhcpv4::Socket::new());
    let resolver = sockets.add(dns::Socket::new(&[], vec![]));
    *NET.lock() = Some(Network {
        dev,
        iface,
        sockets,
        dhcp,
        resolver,
        port: 49152,
        active: 0,
        up: false,
        dns_server: None,
    });
}
pub fn poll(ticks: u64) {
    let mut guard = NET.lock();
    let Some(n) = guard.as_mut() else { return };
    n.dev.budget = 16;
    n.iface.poll(
        Instant::from_millis((ticks * 10) as i64),
        &mut n.dev,
        &mut n.sockets,
    );
    match n.sockets.get_mut::<dhcpv4::Socket>(n.dhcp).poll() {
        Some(dhcpv4::Event::Configured(c)) => {
            let dns = c.dns_servers.first().copied();
            n.iface.update_ip_addrs(|a| {
                a.clear();
                let _ = a.push(IpCidr::Ipv4(c.address));
            });
            n.iface.routes_mut().remove_default_ipv4_route();
            if let Some(ip) = c.router {
                let _ = n.iface.routes_mut().add_default_ipv4_route(ip);
            }
            n.dns_server = dns;
            n.up = true;
            if let Some(ip) = dns {
                n.sockets
                    .get_mut::<dns::Socket>(n.resolver)
                    .update_servers(&[IpAddress::Ipv4(ip)]);
            }
        }
        Some(dhcpv4::Event::Deconfigured) => {
            n.iface.update_ip_addrs(|a| a.clear());
            n.iface.routes_mut().remove_default_ipv4_route();
            n.up = false;
            n.dns_server = None;
            n.sockets
                .get_mut::<dns::Socket>(n.resolver)
                .update_servers(&[]);
        }
        None => (),
    }
}
pub fn status(out: &mut impl core::fmt::Write) {
    let guard = NET.lock();
    let _ = match guard.as_ref() {
        Some(n) if n.up => writeln!(
            out,
            "MewNet DHCP {} DNS {:?} TCP streams={}",
            n.iface.ip_addrs()[0],
            n.dns_server,
            n.active
        ),
        Some(_) => writeln!(out, "MewNet waiting for DHCP"),
        None => writeln!(out, "MewNet offline"),
    };
}

#[derive(Default)]
pub struct Client {
    query: Option<dns::QueryHandle>,
    stream: Option<SocketHandle>,
}
impl Client {
    pub fn resolve(&mut self, name: &str) -> Option<u64> {
        let mut guard = NET.lock();
        let n = guard.as_mut()?;
        if !n.up {
            return Some(0);
        }
        if let Ok(ip) = name.parse::<Ipv4Address>() {
            return Some(u32::from(ip) as u64);
        }
        let socket = n.sockets.get_mut::<dns::Socket>(n.resolver);
        if let Some(id) = self.query {
            match socket.get_query_result(id) {
                Err(dns::GetQueryResultError::Pending) => return Some(0),
                Err(_) => {
                    self.query = None;
                    return None;
                }
                Ok(addrs) => {
                    self.query = None;
                    let IpAddress::Ipv4(ip) = *addrs.first()?;
                    return Some(u32::from(ip) as u64);
                }
            }
        }
        self.query = Some(
            socket
                .start_query(n.iface.context(), name, DnsQueryType::A)
                .ok()?,
        );
        Some(0)
    }
    pub fn connect(&mut self, ip: u64, port: u64) -> Option<()> {
        let mut guard = NET.lock();
        let n = guard.as_mut()?;
        if !n.up || n.active >= 8 || self.stream.is_some() {
            return None;
        }
        let addr = Ipv4Address::from(u32::try_from(ip).ok()?);
        let mut socket = tcp::Socket::new(
            tcp::SocketBuffer::new(vec![0; 16384]),
            tcp::SocketBuffer::new(vec![0; 4096]),
        );
        socket
            .connect(n.iface.context(), (addr, u16::try_from(port).ok()?), n.port)
            .ok()?;
        n.port = n.port.checked_add(1).unwrap_or(49152);
        self.stream = Some(n.sockets.add(socket));
        n.active += 1;
        Some(())
    }
    pub fn send(&self, data: &[u8]) -> Option<u64> {
        let mut guard = NET.lock();
        let s = guard.as_mut()?.sockets.get_mut::<tcp::Socket>(self.stream?);
        if s.state() == tcp::State::SynSent {
            return Some(0);
        }
        Some(s.send_slice(data).ok()? as u64)
    }
    pub fn recv(&self, space: &crate::space::Space, addr: u64, len: u64) -> Option<u64> {
        let mut guard = NET.lock();
        let s = guard.as_mut()?.sockets.get_mut::<tcp::Socket>(self.stream?);
        if !s.can_recv() {
            return Some(if s.may_recv() { 0 } else { u64::MAX - 1 });
        }
        s.recv(|data| {
            let n = data.len().min(len.min(4096) as usize);
            if space.copy_out(addr, &data[..n]).is_some() {
                (n, Some(n as u64))
            } else {
                (0, None)
            }
        })
        .ok()?
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let mut guard = NET.lock();
        if let Some(n) = guard.as_mut() {
            if let Some(id) = self.query.take() {
                n.sockets
                    .get_mut::<dns::Socket>(n.resolver)
                    .cancel_query(id)
            }
            if let Some(h) = self.stream.take() {
                n.sockets.remove(h);
                n.active -= 1;
            }
        }
    }
}
