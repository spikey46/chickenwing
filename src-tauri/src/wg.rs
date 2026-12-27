// ChickenWing - WireGuard inside the app: a userspace tunnel (boringtun) with its own TCP/IP
// stack (smoltcp). There is no network interface, no route and no admin right involved: only
// the sessions that ask for a VPN go through it, the rest of the computer never sees it.
//
// How a session gets in: `ssh -o ProxyCommand="chickenwing wg-pipe <vpn> %h %p"`. That helper
// (this same program, see `pipe`) connects to a listener the app keeps on 127.0.0.1, says
// which VPN and which target it wants, and from then on only copies bytes.
// SPDX-License-Identifier: GPL-3.0-or-later

use base64::Engine;
use boringtun::noise::{Tunn, TunnResult};
use boringtun::x25519::{PublicKey, StaticSecret};
use parking_lot::Mutex;
use smoltcp::iface::{Config as IfaceConfig, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::{dns, tcp};
use smoltcp::time::Instant as SmolInstant;
use smoltcp::wire::{HardwareAddress, IpAddress, IpCidr, Ipv4Address, Ipv6Address};
use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The environment variable that tells the helper where the app listens: "port:token".
pub const ENV: &str = "CHICKENWING_WG";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// A tunnel that no session uses any more is closed after this long.
const IDLE: Duration = Duration::from_secs(60);
/// A session whose far end is silent this long is over (a live one answers the keep-alives).
/// Long enough to sit out a short network outage.
const HUNG: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 180 });
const TCP_BUFFER: usize = 256 * 1024;

// ---------------------------------------------------------------------------------------------
// The config file (wg-quick format)

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub private_key: [u8; 32],
    /// Our addresses inside the tunnel, with their prefix length.
    pub addresses: Vec<(IpAddr, u8)>,
    pub dns: Vec<IpAddr>,
    pub mtu: usize,
    pub peer_key: [u8; 32],
    pub preshared_key: Option<[u8; 32]>,
    /// host:port of the peer, as written.
    pub endpoint: String,
    pub allowed_ips: Vec<String>,
    pub keepalive: Option<u16>,
}

fn key(v: &str, what: &str) -> Result<[u8; 32], String> {
    base64::engine::general_purpose::STANDARD
        .decode(v.trim())
        .ok()
        .and_then(|b| <[u8; 32]>::try_from(b).ok())
        .ok_or(format!("{what} is not a WireGuard key"))
}

fn b64(k: &[u8; 32]) -> String {
    base64::engine::general_purpose::STANDARD.encode(k)
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let (mut private_key, mut peer_key, mut preshared_key) = (None, None, None);
        let (mut addresses, mut dns, mut allowed_ips) = (Vec::new(), Vec::new(), Vec::new());
        let (mut mtu, mut endpoint, mut keepalive) = (1420usize, String::new(), None);
        let (mut section, mut peers) = (String::new(), 0);
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() { continue; }
            if line.starts_with('[') {
                section = line.trim_matches(['[', ']']).trim().to_lowercase();
                if section == "peer" { peers += 1; }
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim().to_lowercase(), v.trim());
            let list = || v.split(',').map(str::trim).filter(|s| !s.is_empty());
            match (section.as_str(), k.as_str()) {
                ("interface", "privatekey") => private_key = Some(key(v, "PrivateKey")?),
                ("interface", "address") => {
                    for a in list() {
                        let (ip, len) = a.split_once('/').unwrap_or((a, ""));
                        let ip: IpAddr = ip.parse().map_err(|_| format!("Address {a} is not an IP address"))?;
                        let max = if ip.is_ipv4() { 32 } else { 128 };
                        let len = if len.is_empty() { max } else { len.parse().ok().filter(|l| *l <= max).ok_or(format!("Address {a}: bad prefix"))? };
                        addresses.push((ip, len));
                    }
                }
                // search domains may be listed here too: only the addresses are servers
                ("interface", "dns") => dns.extend(list().filter_map(|s| s.parse::<IpAddr>().ok())),
                ("interface", "mtu") => mtu = v.parse().ok().filter(|m| (576..=65535).contains(m)).ok_or("MTU is out of range")?,
                ("peer", "publickey") if peers == 1 => peer_key = Some(key(v, "PublicKey")?),
                ("peer", "presharedkey") if peers == 1 => preshared_key = Some(key(v, "PresharedKey")?),
                ("peer", "endpoint") if peers == 1 => endpoint = v.to_string(),
                ("peer", "allowedips") if peers == 1 => allowed_ips.extend(list().map(String::from)),
                ("peer", "persistentkeepalive") if peers == 1 => keepalive = v.parse::<u16>().ok().filter(|k| *k > 0),
                _ => {}
            }
        }
        if peers > 1 { return Err("This config has more than one [Peer]: only one is supported for now".into()); }
        if addresses.is_empty() { return Err("The config has no Address in [Interface]".into()); }
        if endpoint.is_empty() { return Err("The config has no Endpoint in [Peer]".into()); }
        Ok(Config {
            private_key: private_key.ok_or("The config has no PrivateKey in [Interface]")?,
            peer_key: peer_key.ok_or("The config has no PublicKey in [Peer]")?,
            preshared_key, addresses, dns, mtu, endpoint, allowed_ips, keepalive,
        })
    }

    /// The same config, written short: what is kept in the keyring (which holds little).
    pub fn to_text(&self) -> String {
        let join = |v: Vec<String>| v.join(",");
        let mut s = format!("[Interface]\nPrivateKey={}\nAddress={}\n", b64(&self.private_key),
            join(self.addresses.iter().map(|(a, l)| format!("{a}/{l}")).collect()));
        if !self.dns.is_empty() { s += &format!("DNS={}\n", join(self.dns.iter().map(|d| d.to_string()).collect())); }
        if self.mtu != 1420 { s += &format!("MTU={}\n", self.mtu); }
        s += &format!("[Peer]\nPublicKey={}\nEndpoint={}\n", b64(&self.peer_key), self.endpoint);
        if let Some(k) = &self.preshared_key { s += &format!("PresharedKey={}\n", b64(k)); }
        if !self.allowed_ips.is_empty() { s += &format!("AllowedIPs={}\n", self.allowed_ips.join(",")); }
        if let Some(k) = self.keepalive { s += &format!("PersistentKeepalive={k}\n"); }
        s
    }

    /// "10.0.0.2/32, fd00::2/128", for display.
    pub fn address_text(&self) -> String {
        self.addresses.iter().map(|(a, l)| format!("{a}/{l}")).collect::<Vec<_>>().join(", ")
    }
}

// ---------------------------------------------------------------------------------------------
// The network "card" of the TCP/IP stack: two queues of IP packets

struct Queue {
    rx: VecDeque<Vec<u8>>,
    tx: VecDeque<Vec<u8>>,
    mtu: usize,
}

struct Rx(Vec<u8>);
struct Tx<'a>(&'a mut VecDeque<Vec<u8>>);

impl RxToken for Rx {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R { f(&self.0) }
}

impl TxToken for Tx<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let mut packet = vec![0u8; len];
        let r = f(&mut packet);
        self.0.push_back(packet);
        r
    }
}

impl Device for Queue {
    type RxToken<'a> = Rx;
    type TxToken<'a> = Tx<'a>;

    fn receive(&mut self, _: SmolInstant) -> Option<(Rx, Tx<'_>)> {
        let packet = self.rx.pop_front()?;
        Some((Rx(packet), Tx(&mut self.tx)))
    }

    fn transmit(&mut self, _: SmolInstant) -> Option<Tx<'_>> { Some(Tx(&mut self.tx)) }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut c = DeviceCapabilities::default();
        c.medium = Medium::Ip;
        c.max_transmission_unit = self.mtu;
        c
    }
}

// ---------------------------------------------------------------------------------------------
// WireGuard + TCP/IP: IP packets of `sockets` go out encrypted over `udp` and come back

struct Stack {
    udp: UdpSocket,
    /// Where the encrypted packets go. The far end of a test learns it from the first packet.
    peer: Option<SocketAddr>,
    fixed_peer: bool,
    tunn: Tunn,
    iface: Interface,
    queue: Queue,
    sockets: SocketSet<'static>,
    last_timers: Instant,
    /// The time the TCP/IP stack sees, see `now`.
    clock: SmolInstant,
    ticked: Instant,
    buf: Vec<u8>,
    out: Vec<u8>,
}

fn random() -> u128 { uuid::Uuid::new_v4().as_u128() }

impl Stack {
    fn new(udp: UdpSocket, peer: Option<SocketAddr>, private: [u8; 32], peer_key: [u8; 32], preshared: Option<[u8; 32]>,
           keepalive: Option<u16>, addresses: &[(IpAddr, u8)], mtu: usize) -> Result<Stack, String> {
        udp.set_nonblocking(true).map_err(|e| e.to_string())?;
        let tunn = Tunn::new(StaticSecret::from(private), PublicKey::from(peer_key), preshared, keepalive, random() as u32, None).map_err(|e| format!("WireGuard: {e}"))?;
        let mut queue = Queue { rx: VecDeque::new(), tx: VecDeque::new(), mtu };
        let mut config = IfaceConfig::new(HardwareAddress::Ip);
        config.random_seed = random() as u64;
        let clock = SmolInstant::now();
        let mut iface = Interface::new(config, &mut queue, clock);
        iface.update_ip_addrs(|list| {
            for (a, len) in addresses { let _ = list.push(IpCidr::new(IpAddress::from(*a), *len)); }
        });
        // everything that is not ours goes into the tunnel; the gateway address is never used
        let _ = iface.routes_mut().add_default_ipv4_route(Ipv4Address::new(0, 0, 0, 1));
        let _ = iface.routes_mut().add_default_ipv6_route(Ipv6Address::new(0, 0, 0, 0, 0, 0, 0, 1));
        Ok(Stack {
            udp, fixed_peer: peer.is_some(), peer, tunn, iface, queue,
            sockets: SocketSet::new(Vec::new()),
            last_timers: Instant::now(),
            clock,
            ticked: Instant::now(),
            buf: vec![0u8; 65536],
            out: vec![0u8; 65536],
        })
    }

    fn send(udp: &UdpSocket, peer: Option<SocketAddr>, data: &[u8]) {
        if let Some(p) = peer { let _ = udp.send_to(data, p); }
    }

    /// Encrypted packets in, WireGuard timers, the TCP/IP stack, encrypted packets out.
    /// Returns true when something came in.
    fn turn(&mut self) -> bool {
        let mut busy = false;
        for _ in 0..256 {
            let (n, from) = match self.udp.recv_from(&mut self.buf) {
                Ok(x) => x,
                Err(_) => break, // nothing waiting (or an ICMP error surfacing on Windows)
            };
            if self.fixed_peer && Some(from) != self.peer { continue; }
            if !self.fixed_peer { self.peer = Some(from); }
            busy = true;
            let mut datagram = &self.buf[..n];
            loop {
                match self.tunn.decapsulate(None, datagram, &mut self.out) {
                    TunnResult::WriteToNetwork(b) => {
                        Self::send(&self.udp, self.peer, b);
                        datagram = &[]; // a finished handshake releases the packets that waited for it
                        continue;
                    }
                    TunnResult::WriteToTunnelV4(p, _) | TunnResult::WriteToTunnelV6(p, _) => self.queue.rx.push_back(p.to_vec()),
                    _ => {}
                }
                break;
            }
        }
        if self.last_timers.elapsed() >= Duration::from_millis(100) {
            self.last_timers = Instant::now();
            if let TunnResult::WriteToNetwork(b) = self.tunn.update_timers(&mut self.out) {
                Self::send(&self.udp, self.peer, b);
            }
        }
        self.flush();
        busy
    }

    /// A clock that stands still while the computer sleeps: otherwise every session would
    /// look hung on waking up, before its far end had a chance to answer.
    fn now(&mut self) -> SmolInstant {
        let passed = self.ticked.elapsed().min(Duration::from_secs(1));
        self.ticked = Instant::now();
        self.clock += passed.into();
        self.clock
    }

    /// Runs the TCP/IP stack and sends what it produced.
    fn flush(&mut self) {
        loop {
            let now = self.now();
            self.iface.poll(now, &mut self.queue, &mut self.sockets);
            while let Some(packet) = self.queue.tx.pop_front() {
                if let TunnResult::WriteToNetwork(b) = self.tunn.encapsulate(&packet, &mut self.out) {
                    Self::send(&self.udp, self.peer, b);
                }
            }
            if self.queue.rx.is_empty() { break; }
        }
    }

    fn handshaken(&self) -> bool { self.tunn.stats().0.is_some() }
}

/// What a running tunnel tells the app about itself.
#[derive(Default)]
pub struct Live {
    /// Sessions asked for and not ended yet.
    open: AtomicUsize,
    connected: AtomicBool,
    rx: AtomicU64,
    tx: AtomicU64,
}

// ---------------------------------------------------------------------------------------------
// One tunnel = one thread that owns the stack and the connections going through it

pub enum Target { Ip(IpAddr), Name(String) }

pub struct Request {
    pub target: Target,
    pub port: u16,
    /// The helper's connection; it is told "OK" or "ERR why" before any data.
    pub stream: TcpStream,
}

enum State { Resolving(dns::QueryHandle), Connecting(SocketHandle), Open(SocketHandle), Dead }

struct Conn {
    stream: TcpStream,
    port: u16,
    state: State,
    /// Start of the current state; once open, when bytes last moved.
    since: Instant,
    to_local: Vec<u8>,
    to_remote: Vec<u8>,
    local_eof: bool,
    remote_eof: bool,
}

struct Tunnel {
    stack: Stack,
    dns: Option<SocketHandle>,
    conns: Vec<Conn>,
    next_port: u16,
    endpoint: String,
    has_v4: bool,
    live: Arc<Live>,
}

/// Starts the tunnel thread. It ends when the returned sender is dropped.
/// Whoever sends a request counts it in `Live::open` first; the thread counts it out.
pub fn start(cfg: &Config) -> Result<(Sender<Request>, Arc<Live>), String> {
    let peer = cfg.endpoint.to_socket_addrs().ok().and_then(|mut a| a.next())
        .ok_or(format!("WireGuard endpoint {} cannot be resolved", cfg.endpoint))?;
    let bind: SocketAddr = if peer.is_ipv4() { (Ipv4Addr::UNSPECIFIED, 0).into() } else { (Ipv6Addr::UNSPECIFIED, 0).into() };
    let udp = UdpSocket::bind(bind).map_err(|e| format!("WireGuard: {e}"))?;
    let mut stack = Stack::new(udp, Some(peer), cfg.private_key, cfg.peer_key, cfg.preshared_key, cfg.keepalive, &cfg.addresses, cfg.mtu)?;
    let has_v4 = cfg.addresses.iter().any(|(a, _)| a.is_ipv4());
    // one server only: the stack is built with room for one
    let server = cfg.dns.iter().find(|d| d.is_ipv4() == has_v4).or(cfg.dns.first());
    let dns = server.map(|d| stack.sockets.add(dns::Socket::new(&[IpAddress::from(*d)], Vec::new())));
    let mut t = Tunnel { stack, dns, conns: Vec::new(), next_port: 49152 + (random() % 16000) as u16, endpoint: cfg.endpoint.clone(), has_v4, live: Arc::new(Live::default()) };
    let live = t.live.clone();
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new().name("wireguard".into()).spawn(move || t.run(rx)).map_err(|e| e.to_string())?;
    Ok((tx, live))
}

fn refuse(mut stream: &TcpStream, why: &str) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.write_all(format!("ERR {why}\n").as_bytes());
}

impl Tunnel {
    fn run(&mut self, rx: Receiver<Request>) {
        let mut active = Instant::now();
        loop {
            let mut busy = false;
            loop {
                match rx.try_recv() {
                    Ok(r) => { self.open(r); busy = true; }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            busy |= self.stack.turn();
            let (handshake, tx, rx, ..) = self.stack.tunn.stats();
            self.live.connected.store(handshake.is_some(), Relaxed);
            self.live.tx.store(tx as u64, Relaxed);
            self.live.rx.store(rx as u64, Relaxed);
            if self.pump() {
                busy = true;
                self.stack.flush();
            }
            if busy {
                active = Instant::now();
            } else {
                // nothing wakes this thread: keep typing snappy while a session is in use
                let nap = if self.conns.is_empty() { 50 } else if active.elapsed() < Duration::from_secs(2) { 1 } else { 10 };
                std::thread::sleep(Duration::from_millis(nap));
            }
        }
    }

    fn open(&mut self, r: Request) {
        let _ = r.stream.set_nonblocking(true);
        let mut c = Conn { stream: r.stream, port: r.port, state: State::Dead, since: Instant::now(),
            to_local: Vec::new(), to_remote: Vec::new(), local_eof: false, remote_eof: false };
        match r.target {
            Target::Ip(ip) => self.connect(&mut c, IpAddress::from(ip)),
            Target::Name(name) => match self.dns {
                None => refuse(&c.stream, "this VPN has no DNS server for host names"),
                Some(h) => {
                    let kind = if self.has_v4 { smoltcp::wire::DnsQueryType::A } else { smoltcp::wire::DnsQueryType::Aaaa };
                    match self.stack.sockets.get_mut::<dns::Socket>(h).start_query(self.stack.iface.context(), &name, kind) {
                        Ok(q) => c.state = State::Resolving(q),
                        Err(_) => refuse(&c.stream, &format!("{name} is not a host name the VPN's DNS can be asked for")),
                    }
                }
            },
        }
        self.conns.push(c); // a refused one too: pump() counts it out
    }

    fn connect(&mut self, c: &mut Conn, ip: IpAddress) {
        let mut s = tcp::Socket::new(tcp::SocketBuffer::new(vec![0u8; TCP_BUFFER]), tcp::SocketBuffer::new(vec![0u8; TCP_BUFFER]));
        s.set_nagle_enabled(false); // keystrokes should not wait
        s.set_timeout(Some(HUNG.into()));
        s.set_keep_alive(Some((HUNG / 6).into()));
        self.next_port = if self.next_port >= 65000 { 49152 } else { self.next_port + 1 };
        if s.connect(self.stack.iface.context(), (ip, c.port), self.next_port).is_err() {
            c.state = State::Dead;
            return refuse(&c.stream, &format!("{ip} cannot be reached through this VPN"));
        }
        c.state = State::Connecting(self.stack.sockets.add(s));
        c.since = Instant::now();
    }

    /// Moves bytes between the helpers and the tunnel. Returns true when anything moved.
    fn pump(&mut self) -> bool {
        let mut moved = false;
        let mut conns = std::mem::take(&mut self.conns);
        for c in &mut conns {
            match c.state {
                State::Resolving(q) => {
                    let Some(h) = self.dns else { continue };
                    match self.stack.sockets.get_mut::<dns::Socket>(h).get_query_result(q) {
                        Ok(addrs) => match addrs.first() {
                            Some(ip) => { self.connect(c, *ip); moved = true; }
                            None => { refuse(&c.stream, "the VPN's DNS has no address for this host"); c.state = State::Dead; }
                        },
                        Err(dns::GetQueryResultError::Pending) => {
                            if c.since.elapsed() > CONNECT_TIMEOUT {
                                self.stack.sockets.get_mut::<dns::Socket>(h).cancel_query(q);
                                refuse(&c.stream, &self.no_answer("the VPN's DNS server"));
                                c.state = State::Dead;
                            }
                        }
                        Err(_) => { refuse(&c.stream, "the VPN's DNS does not know this host"); c.state = State::Dead; }
                    }
                }
                State::Connecting(h) => {
                    let s = self.stack.sockets.get_mut::<tcp::Socket>(h);
                    if s.may_send() {
                        c.state = State::Open(h);
                        c.since = Instant::now();
                        c.to_local.extend_from_slice(b"OK\n");
                        moved = true;
                    } else if !s.is_active() || c.since.elapsed() > CONNECT_TIMEOUT {
                        let why = if s.is_active() { self.no_answer("the host") } else { "the host refused the connection".to_string() };
                        self.stack.sockets.remove(h);
                        refuse(&c.stream, &why);
                        c.state = State::Dead;
                    }
                }
                State::Open(h) => {
                    let s = self.stack.sockets.get_mut::<tcp::Socket>(h);
                    if copy(c, s) { moved = true; c.since = Instant::now(); }
                    // done when both directions ended, or the far end is gone for good
                    let drained = c.to_local.is_empty() && !s.can_recv();
                    // or our side has left and a far end that is still up does not close
                    let abandoned = c.local_eof && c.since.elapsed() > HUNG;
                    if (c.local_eof && c.to_remote.is_empty() && drained && !s.may_recv()) || (!s.is_active() && drained) || abandoned {
                        s.abort();
                        self.stack.flush();
                        self.stack.sockets.remove(h);
                        c.state = State::Dead;
                    }
                }
                State::Dead => {}
            }
        }
        let before = conns.len();
        conns.retain(|c| !matches!(c.state, State::Dead));
        self.live.open.fetch_sub(before - conns.len(), Relaxed);
        self.conns = conns;
        moved
    }

    fn no_answer(&self, who: &str) -> String {
        if self.stack.handshaken() { format!("no answer from {who} through the VPN") }
        else { format!("no answer from the WireGuard endpoint {} (wrong key or address, or UDP is blocked)", self.endpoint) }
    }
}

/// One round of copying for an open connection, both ways.
fn copy(c: &mut Conn, s: &mut tcp::Socket) -> bool {
    let mut moved = false;
    let mut buf = [0u8; 16384];
    // helper -> tunnel
    if c.to_remote.is_empty() && !c.local_eof {
        match c.stream.read(&mut buf) {
            Ok(0) => { c.local_eof = true; moved = true; }
            Ok(n) => c.to_remote.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::Interrupted => {}
            Err(_) => { c.local_eof = true; moved = true; }
        }
    }
    if !c.to_remote.is_empty() && s.can_send() {
        if let Ok(n) = s.send_slice(&c.to_remote) {
            c.to_remote.drain(..n);
            moved |= n > 0;
        }
    }
    if c.local_eof && c.to_remote.is_empty() && s.may_send() { s.close(); }
    // tunnel -> helper
    if c.to_local.is_empty() && s.can_recv() {
        if let Ok(n) = s.recv_slice(&mut buf) { c.to_local.extend_from_slice(&buf[..n]); }
    }
    if !c.to_local.is_empty() {
        match c.stream.write(&c.to_local) {
            Ok(n) => { c.to_local.drain(..n); moved |= n > 0; }
            Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::Interrupted => {}
            Err(_) => { c.to_local.clear(); c.local_eof = true; s.abort(); moved = true; }
        }
    }
    if !c.remote_eof && c.to_local.is_empty() && !s.can_recv() && !s.may_recv() {
        c.remote_eof = true;
        let _ = c.stream.shutdown(std::net::Shutdown::Write);
        moved = true;
    }
    moved
}

// ---------------------------------------------------------------------------------------------
// The app side: a listener on 127.0.0.1 the helpers connect to, and the running tunnels

struct Running {
    tx: Sender<Request>,
    live: Arc<Live>,
    /// Since when no session uses it.
    idle: Option<Instant>,
}

/// A running VPN, for the UI. One that is not running is not listed.
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Status {
    pub id: String,
    /// The peer has answered; false = still trying.
    pub connected: bool,
    pub sessions: usize,
    /// Bytes received and sent, encrypted.
    pub rx: u64,
    pub tx: u64,
}

struct Inner {
    env: String,
    token: String,
    tunnels: Mutex<HashMap<String, Running>>,
    /// The config text of a VPN, by its id (from the keyring).
    config: Box<dyn Fn(&str) -> Option<String> + Send + Sync>,
}

#[derive(Clone)]
pub struct Vpns(Arc<Inner>);

impl Vpns {
    pub fn new(config: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> Result<Vpns, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| format!("WireGuard: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let token = format!("{:032x}", random());
        let vpns = Vpns(Arc::new(Inner { env: format!("{port}:{token}"), token, tunnels: Mutex::new(HashMap::new()), config: Box::new(config) }));
        let me = vpns.clone();
        std::thread::Builder::new().name("wireguard-listener".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                let me = me.clone();
                std::thread::spawn(move || {
                    if let Err(why) = me.serve(&stream) { refuse(&stream, &why); }
                });
            }
        }).map_err(|e| e.to_string())?;
        let me = vpns.clone();
        std::thread::Builder::new().name("wireguard-idle".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_secs(5));
            me.close_idle(IDLE);
        }).map_err(|e| e.to_string())?;
        Ok(vpns)
    }

    fn close_idle(&self, after: Duration) {
        self.0.tunnels.lock().retain(|_, t| {
            if t.live.open.load(Relaxed) > 0 { t.idle = None; return true; }
            t.idle.get_or_insert_with(Instant::now).elapsed() < after
        });
    }

    /// The VPNs that are running now.
    pub fn status(&self) -> Vec<Status> {
        self.0.tunnels.lock().iter().map(|(id, t)| Status {
            id: id.clone(),
            connected: t.live.connected.load(Relaxed),
            sessions: t.live.open.load(Relaxed),
            rx: t.live.rx.load(Relaxed),
            tx: t.live.tx.load(Relaxed),
        }).collect()
    }

    /// The value of `ENV` for a session that may use a VPN.
    pub fn env(&self) -> &str { &self.0.env }

    /// Stops a VPN's tunnel, which ends the sessions that go through it.
    pub fn stop(&self, id: &str) { self.0.tunnels.lock().remove(id); }

    /// One helper: "token vpn host port\n", then the tunnel thread takes over.
    fn serve(&self, mut stream: &TcpStream) -> Result<(), String> {
        stream.set_read_timeout(Some(Duration::from_secs(5))).map_err(|e| e.to_string())?;
        let mut line = Vec::new();
        let mut byte = [0u8; 1];
        while stream.read(&mut byte).map_err(|e| e.to_string())? == 1 && byte[0] != b'\n' {
            line.push(byte[0]);
            if line.len() > 600 { return Err("bad request".into()); }
        }
        let line = String::from_utf8(line).map_err(|_| "bad request")?;
        let mut words = line.split_whitespace();
        let (Some(token), Some(vpn), Some(host), Some(port), None) = (words.next(), words.next(), words.next(), words.next(), words.next())
            else { return Err("bad request".into()) };
        if token != self.0.token { return Err("this session does not belong to the running ChickenWing".into()); }
        let port: u16 = port.parse().map_err(|_| "bad port")?;
        // ssh writes IPv6 addresses bare; a name is resolved by the VPN's own DNS
        let target = match host.trim_matches(['[', ']']).parse::<IpAddr>() {
            Ok(ip) => Target::Ip(ip),
            Err(_) => Target::Name(host.to_string()),
        };
        stream.set_read_timeout(None).map_err(|e| e.to_string())?;
        let request = Request { target, port, stream: stream.try_clone().map_err(|e| e.to_string())? };
        // counted and sent under the lock, so the tunnel is not closed as idle in between
        let mut tunnels = self.0.tunnels.lock();
        if !tunnels.contains_key(vpn) {
            let text = (self.0.config)(vpn).ok_or("this VPN's key is not on this computer: import its config again")?;
            let (tx, live) = start(&Config::parse(&text)?)?;
            tunnels.insert(vpn.to_string(), Running { tx, live, idle: None });
        }
        let t = &tunnels[vpn];
        t.live.open.fetch_add(1, Relaxed);
        t.tx.send(request).map_err(|_| "the VPN stopped".to_string())
    }
}

// ---------------------------------------------------------------------------------------------
// The helper: `chickenwing wg-pipe <vpn> <host> <port>`, run by ssh as its ProxyCommand

/// Copies stdin/stdout to the target through the app's tunnel. Returns the exit code.
pub fn pipe(args: &[String]) -> i32 {
    match pipe_inner(args) {
        Ok(()) => 0,
        Err(e) => { eprintln!("ChickenWing VPN: {e}"); 1 }
    }
}

fn pipe_inner(args: &[String]) -> Result<(), String> {
    let [vpn, host, port] = args else { return Err("usage: wg-pipe <vpn> <host> <port>".into()) };
    let env = std::env::var(ENV).map_err(|_| "this only works in a session opened by ChickenWing")?;
    let (app_port, token) = env.split_once(':').ok_or("bad environment")?;
    let app_port: u16 = app_port.parse().map_err(|_| "bad environment")?;
    let mut sock = TcpStream::connect((Ipv4Addr::LOCALHOST, app_port)).map_err(|_| "ChickenWing is not running any more")?;
    let _ = sock.set_nodelay(true);
    sock.write_all(format!("{token} {vpn} {host} {port}\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while sock.read(&mut byte).map_err(|e| e.to_string())? == 1 && byte[0] != b'\n' { line.push(byte[0]); }
    let line = String::from_utf8_lossy(&line).into_owned();
    if line != "OK" {
        return Err(line.strip_prefix("ERR ").unwrap_or(if line.is_empty() { "the VPN closed the connection" } else { &line }).to_string());
    }
    let mut up = sock.try_clone().map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let mut buf = [0u8; 16384];
        let mut stdin = std::io::stdin().lock();
        loop {
            match stdin.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => if up.write_all(&buf[..n]).is_err() { break },
            }
        }
        let _ = up.shutdown(std::net::Shutdown::Write);
    });
    let mut buf = [0u8; 16384];
    let mut stdout = std::io::stdout().lock();
    loop {
        match sock.read(&mut buf) {
            Ok(0) | Err(_) => return Ok(()),
            Ok(n) => if stdout.write_all(&buf[..n]).and_then(|_| stdout.flush()).is_err() { return Ok(()) },
        }
    }
}

/// `-o ProxyCommand=...` that sends a session through the VPN.
pub fn proxy_args(vpn: &str) -> Result<Vec<String>, String> {
    // the id ends up in a command line that a shell reads
    if vpn.is_empty() || !vpn.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') { return Err("This VPN has a bad id".into()); }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy().replace('%', "%%"); // ssh expands % in the command
    let quoted = if cfg!(windows) { format!("\"{exe}\"") } else { format!("'{}'", exe.replace('\'', "'\\''")) };
    Ok(vec!["-o".into(), format!("ProxyCommand={quoted} wg-pipe {vpn} %h %p")])
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONF: &str = "# laptop\n[Interface]\nPrivateKey = aAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAEA=\nAddress = 10.8.0.2/24, fd00::2\nDNS = 10.8.0.1, corp.lan\n\n[Peer]\nPublicKey = AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=\nPresharedKey = AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI=\nEndpoint = vpn.example.org:51820\nAllowedIPs = 10.8.0.0/24, 192.168.1.0/24\nPersistentKeepalive = 25\n";

    #[test]
    fn config_parses_and_survives_the_keyring_form() {
        let c = Config::parse(CONF).unwrap();
        assert_eq!(c.addresses, vec![("10.8.0.2".parse().unwrap(), 24), ("fd00::2".parse().unwrap(), 128)]);
        assert_eq!(c.dns, vec!["10.8.0.1".parse::<IpAddr>().unwrap()]);
        assert_eq!((c.endpoint.as_str(), c.keepalive, c.mtu), ("vpn.example.org:51820", Some(25), 1420));
        assert_eq!(c.peer_key, [1u8; 32]);
        assert_eq!(c.preshared_key, Some([2u8; 32]));
        assert_eq!(c.allowed_ips, vec!["10.8.0.0/24", "192.168.1.0/24"]);
        assert!(c.to_text().len() < 600); // the Windows keyring holds 1280 characters
        assert_eq!(Config::parse(&c.to_text()).unwrap(), c);
    }

    #[test]
    fn config_says_what_is_missing() {
        assert!(Config::parse("[Interface]\nAddress=10.0.0.2\n").unwrap_err().contains("Endpoint"));
        assert!(Config::parse(&CONF.replace("aAAA", "!!!!")).unwrap_err().contains("PrivateKey"));
        assert!(Config::parse(&format!("{CONF}[Peer]\nPublicKey = x\n")).unwrap_err().contains("more than one"));
    }

    fn keypair(seed: u8) -> ([u8; 32], [u8; 32]) {
        let secret = StaticSecret::from([seed; 32]);
        (secret.to_bytes(), PublicKey::from(&secret).to_bytes())
    }

    const NEVER_CLOSES: usize = 1;
    const VANISHED: usize = 2;

    /// The far end of the tunnel: the same stack, with a TCP service on 10.9.0.1:22 that
    /// greets and then echoes in upper case. `mood` can make it misbehave.
    fn far_end(private: [u8; 32], peer_key: [u8; 32], mood: Arc<AtomicUsize>) -> SocketAddr {
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = udp.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut stack = Stack::new(udp, None, private, peer_key, None, None, &[("10.9.0.1".parse().unwrap(), 24)], 1420).unwrap();
            let mut s = tcp::Socket::new(tcp::SocketBuffer::new(vec![0u8; 65536]), tcp::SocketBuffer::new(vec![0u8; 65536]));
            s.listen(22).unwrap();
            let h = stack.sockets.add(s);
            let mut greeted = false;
            loop {
                if mood.load(Relaxed) == VANISHED { return; }
                let busy = stack.turn();
                let s = stack.sockets.get_mut::<tcp::Socket>(h);
                if s.may_send() && !greeted { s.send_slice(b"SSH-2.0-test\r\n").unwrap(); greeted = true; }
                let mut buf = [0u8; 4096];
                if s.can_recv() && s.can_send() {
                    let n = s.recv_slice(&mut buf).unwrap();
                    s.send_slice(&buf[..n].to_ascii_uppercase()).unwrap();
                }
                if greeted && !s.may_recv() && mood.load(Relaxed) != NEVER_CLOSES { s.close(); }
                if !s.is_open() { s.listen(22).unwrap(); greeted = false; } // ready for the next one
                stack.flush();
                if !busy { std::thread::sleep(Duration::from_millis(1)); }
            }
        });
        addr
    }

    fn read_some(s: &mut TcpStream, want: usize) -> String {
        let mut got = Vec::new();
        let mut buf = [0u8; 65536];
        while got.len() < want {
            let n = s.read(&mut buf).unwrap();
            if n == 0 { break; }
            got.extend_from_slice(&buf[..n]);
        }
        String::from_utf8(got).unwrap()
    }

    #[test]
    fn a_helper_reaches_a_host_through_the_tunnel() {
        let (server_private, server_public) = keypair(7);
        let (client_private, client_public) = keypair(9);
        let endpoint = far_end(server_private, client_public, Arc::default());
        let conf = Config {
            private_key: client_private, addresses: vec![("10.9.0.2".parse().unwrap(), 32)], dns: vec![], mtu: 1420,
            peer_key: server_public, preshared_key: None, endpoint: endpoint.to_string(), allowed_ips: vec![], keepalive: None,
        }.to_text();
        let vpns = Vpns::new(move |id| (id == "office").then(|| conf.clone())).unwrap();
        let (port, token) = vpns.env().split_once(':').unwrap();
        let ask = |line: String| {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port.parse::<u16>().unwrap())).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            s.write_all(line.as_bytes()).unwrap();
            s
        };

        let mut s = ask(format!("{token} office 10.9.0.1 22\n"));
        assert_eq!(read_some(&mut s, 17), "OK\nSSH-2.0-test\r\n");
        // more than one packet each way
        let big = "chicken wing ".repeat(4000);
        s.write_all(big.as_bytes()).unwrap();
        assert_eq!(read_some(&mut s, big.len()), big.to_uppercase());
        let st = vpns.status();
        assert_eq!((st.len(), st[0].id.as_str(), st[0].connected, st[0].sessions), (1, "office", true, 1));
        assert!(st[0].rx > 50_000 && st[0].tx > 50_000);
        vpns.close_idle(Duration::ZERO);
        assert_eq!(vpns.status().len(), 1); // in use: stays
        s.shutdown(std::net::Shutdown::Write).unwrap();
        assert_eq!(read_some(&mut s, 1), ""); // the far end closes after us

        assert!(read_some(&mut ask(format!("{token} office 10.9.0.1 23\n")), 99).starts_with("ERR the host refused"));
        assert!(read_some(&mut ask(format!("{token} office db.corp.lan 22\n")), 99).starts_with("ERR this VPN has no DNS"));
        assert!(read_some(&mut ask(format!("{token} home 10.9.0.1 22\n")), 99).starts_with("ERR this VPN's key is not on this computer"));
        assert!(read_some(&mut ask("wrong office 10.9.0.1 22\n".into()), 99).starts_with("ERR this session does not belong"));

        // every session is over: the count is back to zero and the idle tunnel is closed
        let t0 = Instant::now();
        while vpns.status()[0].sessions > 0 && t0.elapsed() < Duration::from_secs(10) { std::thread::sleep(Duration::from_millis(10)); }
        assert_eq!(vpns.status()[0].sessions, 0);
        vpns.close_idle(Duration::from_secs(60));
        assert_eq!(vpns.status().len(), 1); // not idle for long enough yet
        vpns.close_idle(Duration::ZERO);
        assert_eq!(vpns.status(), vec![]);
        // and it comes back when a session needs it
        assert_eq!(read_some(&mut ask(format!("{token} office 10.9.0.1 22\n")), 17), "OK\nSSH-2.0-test\r\n");
    }

    #[test]
    fn a_hung_session_ends_and_a_quiet_one_stays() {
        let (server_private, server_public) = keypair(11);
        let (client_private, client_public) = keypair(13);
        for how in [NEVER_CLOSES, VANISHED] {
            let mood = Arc::new(AtomicUsize::new(0));
            let endpoint = far_end(server_private, client_public, mood.clone());
            let conf = Config {
                private_key: client_private, addresses: vec![("10.9.0.2".parse().unwrap(), 32)], dns: vec![], mtu: 1420,
                peer_key: server_public, preshared_key: None, endpoint: endpoint.to_string(), allowed_ips: vec![], keepalive: None,
            }.to_text();
            let vpns = Vpns::new(move |_| Some(conf.clone())).unwrap();
            let (port, token) = vpns.env().split_once(':').unwrap();
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port.parse::<u16>().unwrap())).unwrap();
            s.set_read_timeout(Some(HUNG * 5)).unwrap();
            s.write_all(format!("{token} office 10.9.0.1 22\n").as_bytes()).unwrap();
            assert_eq!(read_some(&mut s, 17), "OK\nSSH-2.0-test\r\n");
            // nobody types for longer than the limit: still there
            std::thread::sleep(HUNG + Duration::from_secs(2));
            s.write_all(b"egg").unwrap();
            assert_eq!(read_some(&mut s, 3), "EGG");

            mood.store(how, Relaxed);
            if how == NEVER_CLOSES { s.shutdown(std::net::Shutdown::Write).unwrap(); }
            let t0 = Instant::now();
            while vpns.status()[0].sessions > 0 && t0.elapsed() < HUNG * 4 { std::thread::sleep(Duration::from_millis(20)); }
            assert_eq!(vpns.status()[0].sessions, 0, "mood {how}");
            assert_eq!(read_some(&mut s, 1), ""); // ssh is told
            vpns.close_idle(Duration::ZERO);
            assert_eq!(vpns.status(), vec![]);
        }
    }

    #[test]
    fn the_stack_does_not_notice_sleep() {
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut stack = Stack::new(udp, None, [1; 32], [2; 32], None, None, &[], 1420).unwrap();
        let before = stack.clock;
        stack.ticked = Instant::now().checked_sub(Duration::from_secs(30)).unwrap();
        assert_eq!(stack.now() - before, smoltcp::time::Duration::from_secs(1));
    }

    /// The whole way with the real programs: `ssh` runs the built app as its ProxyCommand and
    /// logs in to a host behind a real WireGuard peer. Needs that peer, so it is run by hand:
    /// CW_E2E_CONF=<wg config> CW_E2E_BIN=<chickenwing binary> CW_E2E_SSH="<ssh arguments>"
    /// cargo test real_ssh -- --ignored
    #[test]
    #[ignore]
    fn real_ssh_through_a_real_peer() {
        let conf = std::fs::read_to_string(std::env::var("CW_E2E_CONF").unwrap()).unwrap();
        let conf = Config::parse(&conf).unwrap().to_text();
        let vpns = Vpns::new(move |_| Some(conf.clone())).unwrap();
        let bin = std::env::var("CW_E2E_BIN").unwrap();
        let out = std::process::Command::new("ssh")
            .args(["-o", &format!("ProxyCommand='{bin}' wg-pipe e2e %h %p")])
            .args(std::env::var("CW_E2E_SSH").unwrap().split_whitespace())
            .env(ENV, vpns.env())
            .output().unwrap();
        println!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success());
    }

    #[test]
    fn proxy_command_quotes_the_program() {
        let a = proxy_args("abc").unwrap();
        assert_eq!(a[0], "-o");
        assert!(a[1].starts_with("ProxyCommand=") && a[1].ends_with(" wg-pipe abc %h %p"));
        assert!(proxy_args("x; rm -rf ~").is_err());
    }
}
