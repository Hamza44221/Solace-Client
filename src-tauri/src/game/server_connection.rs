use std::{
    net::SocketAddr,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use super::servers::{resolve_server, ServerAddress};

const CONNECTION_TIMEOUT: Duration = Duration::from_secs(120);
const SOCKET_POLL: Duration = Duration::from_secs(1);

enum Signal {
    Connect(ServerAddress),
    Joined(Option<ServerAddress>),
    Leave(&'static str),
}

fn logged_address(target: &str) -> Option<ServerAddress> {
    let (host, port) = target.rsplit_once(", ").map_or((target, None), |(host, port)| (host, Some(port)));
    let mut address = ServerAddress::parse(host).ok()?;
    if let Some(port) = port {
        let port = port.trim().parse::<u16>().ok().filter(|port| *port != 0)?;
        address.port = (port != 25565).then_some(port);
    }
    Some(address)
}

fn signal(line: &str) -> Option<Signal> {
    let (prefix, message) = line.split_once("]: ").unwrap_or(("", line));
    let message = message.trim();
    if message.starts_with("Starting integrated minecraft server") && prefix.contains("[Server thread/") {
        return Some(Signal::Leave("singleplayer"));
    }
    if !prefix.is_empty() && !["[Render thread/", "[Client thread/", "[Netty Client IO", "[Netty Client #"]
        .iter().any(|thread| prefix.contains(thread))
    {
        return None;
    }
    if let Some(target) = message.strip_prefix("Connecting to ") {
        return logged_address(target).map(Signal::Connect);
    }
    if let Some(target) = message.strip_prefix("Joined server") {
        if target.is_empty() || target.starts_with([' ', ':']) {
            let target = target.trim_start_matches([' ', ':']);
            return Some(Signal::Joined(logged_address(target)));
        }
    }
    if message.strip_prefix("Loaded ").and_then(|rest| rest.strip_suffix(" advancements"))
        .is_some_and(|count| count.parse::<u32>().is_ok())
    {
        return Some(Signal::Joined(None));
    }
    if ["Disconnected", "Disconnecting", "Lost connection", "Connection lost", "Failed to connect", "Couldn't connect to server", "Timed out", "Stopping!"]
        .iter().any(|start| message.starts_with(start))
    {
        return Some(Signal::Leave("disconnect-log"));
    }
    None
}

struct Connection {
    address: String,
    started: Instant,
    joined: bool,
    missing_socket_polls: u8,
    endpoints: Vec<SocketAddr>,
    port: u16,
    peer: Option<SocketAddr>,
    resolution: Receiver<(Vec<SocketAddr>, u16)>,
}

pub(super) struct ConnectionWatch {
    pid: u32,
    next_check: Instant,
    connection: Option<Connection>,
    reason: &'static str,
}

impl ConnectionWatch {
    pub(super) fn new(pid: u32) -> Self {
        Self { pid, next_check: Instant::now(), connection: None, reason: "idle" }
    }

    pub(super) fn connect(&mut self, address: ServerAddress, source: &'static str) {
        let display = address.to_string();
        if self.connection.as_ref().is_some_and(|connection| connection.address == display) { return }
        let (tx, resolution) = mpsc::channel();
        let port = address.port.unwrap_or(25565);
        tauri::async_runtime::spawn(async move {
            let _ = tx.send(resolve_server(&address).await);
        });
        self.connection = Some(Connection {
            address: display, port, resolution, started: Instant::now(),
            joined: false, missing_socket_polls: 0, endpoints: Vec::new(), peer: None,
        });
        self.reason = source;
        self.next_check = Instant::now();
    }

    pub(super) fn reason(&self) -> &'static str { self.reason }

    pub(super) fn read_log(&mut self, text: &str, source: &'static str) {
        for line in text.lines() {
            match signal(line) {
                Some(Signal::Connect(address)) => self.connect(address, source),
                Some(Signal::Joined(address)) => {
                    if let Some(address) = address { self.connect(address, source); }
                    if let Some(connection) = &mut self.connection { connection.joined = true; }
                }
                Some(Signal::Leave(reason)) => { self.connection = None; self.reason = reason; },
                None => {}
            }
        }
    }

    pub(super) fn active_address(&mut self) -> Option<String> {
        let connection = self.connection.as_mut()?;
        if Instant::now() >= self.next_check {
            self.next_check = Instant::now() + SOCKET_POLL;
            if let Ok((endpoints, port)) = connection.resolution.try_recv() {
                connection.endpoints = endpoints;
                connection.port = port;
            }
            if let Some(peers) = established_peers(self.pid) {
                let peer = peers.into_iter().find(|peer| {
                    if let Some(current) = connection.peer { return *peer == current; }
                    if connection.endpoints.is_empty() { return peer.port() == connection.port; }
                    connection.endpoints.iter().any(|endpoint| {
                        endpoint.port() == peer.port() && endpoint.ip().to_canonical() == peer.ip().to_canonical()
                    })
                });
                if let Some(peer) = peer {
                    connection.peer = Some(peer);
                    connection.missing_socket_polls = 0;
                } else if connection.peer.is_some() {
                    connection.missing_socket_polls += 1;
                    if connection.missing_socket_polls >= 2 {
                        self.connection = None;
                        self.reason = "socket-closed";
                        return None;
                    }
                }
            }
        }
        if connection.peer.is_none() && !connection.joined && connection.started.elapsed() >= CONNECTION_TIMEOUT {
            self.connection = None;
            self.reason = "connection-timeout";
            return None;
        }
        Some(connection.address.clone())
    }
}

#[cfg(not(windows))]
fn established_peers(_: u32) -> Option<Vec<SocketAddr>> { None }

#[cfg(windows)]
fn established_peers(pid: u32) -> Option<Vec<SocketAddr>> {
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV6};
    use windows_sys::Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR},
        NetworkManagement::IpHelper::{
            GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
            MIB_TCP_STATE_ESTAB, TCP_TABLE_OWNER_PID_CONNECTIONS,
        },
        Networking::WinSock::{AF_INET, AF_INET6},
    };

    fn collect<Row: Copy>(family: u16, mut read: impl FnMut(Row)) -> Option<()> {
        let mut size = 0;
        // The first call asks Windows for the required byte count.
        let result = unsafe {
            GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, family.into(), TCP_TABLE_OWNER_PID_CONNECTIONS, 0)
        };
        if result != ERROR_INSUFFICIENT_BUFFER || size < 4 { return None; }
        for _ in 0..3 {
            let mut storage = vec![0u32; (size as usize).div_ceil(4)];
            let result = unsafe {
                GetExtendedTcpTable(storage.as_mut_ptr().cast(), &mut size, 0, family.into(), TCP_TABLE_OWNER_PID_CONNECTIONS, 0)
            };
            if result == ERROR_INSUFFICIENT_BUFFER { continue; }
            if result != NO_ERROR || size < 4 || size as usize > storage.len() * 4 { return None; }
            let row_size = std::mem::size_of::<Row>();
            let count = (storage[0] as usize).min((size as usize - 4) / row_size);
            for index in 0..count {
                // Both Windows layouts put the rows immediately after the DWORD count.
                let row = unsafe { storage.as_ptr().cast::<u8>().add(4 + index * row_size).cast::<Row>().read_unaligned() };
                read(row);
            }
            return Some(());
        }
        None
    }

    let mut peers = Vec::new();
    let v4 = collect(AF_INET, |row: MIB_TCPROW_OWNER_PID| {
        if row.dwOwningPid == pid && row.dwState == MIB_TCP_STATE_ESTAB as u32 {
            let ip = Ipv4Addr::from(row.dwRemoteAddr.to_ne_bytes());
            peers.push(SocketAddr::from((ip, u16::from_be(row.dwRemotePort as u16))));
        }
    });
    let v6 = collect(AF_INET6, |row: MIB_TCP6ROW_OWNER_PID| {
        if row.dwOwningPid == pid && row.dwState == MIB_TCP_STATE_ESTAB as u32 {
            peers.push(SocketAddrV6::new(Ipv6Addr::from(row.ucRemoteAddr),
                u16::from_be(row.dwRemotePort as u16), 0, row.dwRemoteScopeId).into());
        }
    });
    v4.or(v6).map(|_| peers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiplayer_logs_distinguish_connect_join_leave_and_chat() {
        let Some(Signal::Connect(address)) = signal("[09:00:00] [Render thread/INFO]: Connecting to mc.hypixel.net, 25565") else { panic!("missing address") };
        assert_eq!(address.to_string(), "mc.hypixel.net");
        let Some(Signal::Connect(address)) = signal("[09:00:00] [Client thread/INFO]: Connecting to ::1, 25571") else { panic!("missing address") };
        assert_eq!(address.to_string(), "[::1]:25571");
        assert!(matches!(signal("[09:00:00] [Render thread/INFO]: Loaded 35 advancements"), Some(Signal::Joined(None))));
        assert!(matches!(signal("[09:00:00] [Server thread/INFO]: Starting integrated minecraft server version 1.21.11"), Some(Signal::Leave("singleplayer"))));
        assert!(matches!(signal("[09:00:00] [Netty Client IO #2/INFO]: Lost connection: timed out"), Some(Signal::Leave("disconnect-log"))));
        assert!(signal("[09:00:00] [Render thread/INFO]: [CHAT] Connecting to fake.example.net, 25565").is_none());
    }

    #[test]
    fn quick_join_and_log_changes_are_visible_without_advancements_or_dns() {
        let mut watch = ConnectionWatch::new(0);
        watch.connect(ServerAddress::parse("EU.Minemen.Club").unwrap(), "quick-join");
        assert_eq!(watch.active_address().as_deref(), Some("eu.minemen.club"));
        assert_eq!(watch.reason(), "quick-join");
        watch.read_log("[13:28:07] [Render thread/INFO]: Connecting to mc.hypixel.net", "latest.log");
        assert_eq!(watch.active_address().as_deref(), Some("mc.hypixel.net"));
        watch.read_log("[13:29:49] [Render thread/INFO]: Joined server: as.minemen.club, 25565", "latest.log");
        assert_eq!(watch.active_address().as_deref(), Some("as.minemen.club"));
        watch.read_log("[13:31:49] [Render thread/WARN]: Timed out", "latest.log");
        assert!(watch.active_address().is_none());
        watch.read_log("[13:32:01] [Render thread/INFO]: Connecting to mc.hypixel.net, 25565\n[13:34:00] [Render thread/INFO]: Stopping!", "latest.log");
        assert!(watch.active_address().is_none());
    }

    #[cfg(windows)]
    #[test]
    fn socket_snapshot_matches_the_owning_process_and_drops_closed_connections() {
        use std::net::{TcpListener, TcpStream};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let socket = TcpStream::connect(address).unwrap();
        let (server, _) = listener.accept().unwrap();
        assert!(established_peers(std::process::id()).unwrap().contains(&address));
        let mut watch = ConnectionWatch::new(std::process::id());
        watch.read_log(&format!("[09:00:00] [Render thread/INFO]: Connecting to 127.0.0.1, {}", address.port()), "latest.log");
        assert_eq!(watch.active_address(), Some(address.to_string()));
        drop(socket);
        drop(server);
        for _ in 0..20 {
            if !established_peers(std::process::id()).unwrap().contains(&address) {
                watch.next_check = Instant::now();
                assert_eq!(watch.active_address(), Some(address.to_string()));
                watch.next_check = Instant::now();
                assert!(watch.active_address().is_none());
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("closed socket still appeared established");
    }
}
