use std::{fmt, io, net::{IpAddr, Ipv6Addr, SocketAddr}, time::{Duration, Instant}};

use hickory_resolver::{proto::rr::RData, TokioResolver};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use url::Host;

pub(crate) mod icons;

const DEFAULT_PORT: u16 = 25565;
const STATUS_TIMEOUT: Duration = Duration::from_secs(5);
const PONG_TIMEOUT: Duration = Duration::from_millis(750);
const MAX_PACKET_BYTES: u32 = 128 * 1024;
const INVALID_ADDRESS: &str = "Enter a Java server address, such as play.example.com:25565.";

pub(super) struct ServerAddress {
    pub host: String,
    pub port: Option<u16>,
}

impl ServerAddress {
    pub(super) fn parse(address: &str) -> Result<Self, String> {
        let address = address.trim();
        let invalid = || INVALID_ADDRESS.to_owned();
        let (host, port) = if let Ok(ip) = address.parse::<Ipv6Addr>() {
            (ip.to_string(), None)
        } else if let Some(rest) = address.strip_prefix('[') {
            let (host, suffix) = rest.split_once(']').ok_or_else(invalid)?;
            let ip = host.parse::<Ipv6Addr>().map_err(|_| invalid())?;
            let port = if suffix.is_empty() {
                None
            } else {
                Some(suffix.strip_prefix(':').ok_or_else(invalid)?)
            };
            (ip.to_string(), port)
        } else {
            let (host, port) = address
                .split_once(':')
                .map_or((address, None), |(host, port)| (host, Some(port)));
            let valid_host = host.len() <= 253
                && host.trim_end_matches('.').split('.').all(|label| {
                    !label.is_empty()
                        && label.len() <= 63
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
                });
            if !valid_host {
                return Err(invalid());
            }
            let parsed = Host::parse(host.trim_end_matches('.')).map_err(|_| invalid())?;
            (parsed.to_string(), port)
        };
        let port = port
            .map(|value| {
                value
                    .parse::<u16>()
                    .ok()
                    .filter(|&port| port > 0 && value.bytes().all(|byte| byte.is_ascii_digit()))
                    .ok_or_else(invalid)
            })
            .transpose()?;
        Ok(Self { host, port })
    }
}

impl fmt::Display for ServerAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(formatter, "[{}]", self.host)?;
        } else {
            formatter.write_str(&self.host)?;
        }
        if let Some(port) = self.port {
            write!(formatter, ":{port}")?;
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
struct Players {
    online: u32,
    max: u32,
}

#[derive(Deserialize)]
struct StatusResponse {
    description: Value,
    players: Option<Players>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    motd: String,
    online_players: Option<u32>,
    max_players: Option<u32>,
    latency_ms: u64,
    #[serde(skip)]
    public_peer: bool,
}

#[tauri::command]
pub async fn ping_server(ip: String) -> Result<Option<ServerStatus>, String> {
    let address = ServerAddress::parse(&ip)?;
    Ok(read_status(&address).await)
}

async fn read_status(address: &ServerAddress) -> Option<ServerStatus> {
    let ping = rand::random::<u64>().to_be_bytes();
    let Ok(Ok((mut stream, status, sent))) =
        timeout(STATUS_TIMEOUT, request_status(address, ping)).await
    else {
        return None;
    };
    let status_latency = sent.elapsed();
    let public_peer = stream.peer_addr().is_ok_and(|peer| public_ip(peer.ip()));

    // Servers and proxies that close after sending status are still reachable.
    let latency = match timeout(PONG_TIMEOUT, read_packet(&mut stream)).await {
        Ok(Ok(packet)) if packet.first() == Some(&1) && packet[1..] == ping => sent.elapsed(),
        _ => status_latency,
    };
    let mut motd = String::new();
    append_chat(&status.description, &mut motd);
    Some(ServerStatus {
        motd: plain_motd(&motd),
        online_players: status.players.as_ref().map(|players| players.online),
        max_players: status.players.map(|players| players.max),
        latency_ms: latency.as_millis().max(1) as u64,
        public_peer,
    })
}

async fn connection_target(address: &ServerAddress) -> (String, u16) {
    let port = address.port.unwrap_or(DEFAULT_PORT);
    if port == DEFAULT_PORT && address.host.parse::<IpAddr>().is_err() {
        if let Ok(Some(redirect)) = timeout(PONG_TIMEOUT, minecraft_srv(&address.host)).await {
            return redirect;
        }
    }
    (address.host.clone(), port)
}

pub(super) async fn resolve_server(address: &ServerAddress) -> (Vec<SocketAddr>, u16) {
    let (host, port) = connection_target(address).await;
    let endpoints = match timeout(STATUS_TIMEOUT, tokio::net::lookup_host((host, port))).await {
        Ok(Ok(addrs)) => addrs.collect(),
        _ => Vec::new(),
    };
    (endpoints, port)
}

async fn request_status(
    address: &ServerAddress,
    ping: [u8; 8],
) -> io::Result<(TcpStream, StatusResponse, Instant)> {
    let port = address.port.unwrap_or(DEFAULT_PORT);
    let (target, target_port) = connection_target(address).await;
    let mut stream = TcpStream::connect((target, target_port)).await?;

    // Protocol 767 is Minecraft 1.21.1. Status queries do not log in.
    let mut handshake = vec![0];
    write_varint(&mut handshake, 767);
    write_varint(&mut handshake, address.host.len() as u32);
    handshake.extend_from_slice(address.host.as_bytes());
    handshake.extend_from_slice(&port.to_be_bytes());
    handshake.push(1);

    let mut request = Vec::with_capacity(handshake.len() + 14);
    write_varint(&mut request, handshake.len() as u32);
    request.extend_from_slice(&handshake);
    request.extend_from_slice(&[1, 0, 9, 1]);
    request.extend_from_slice(&ping);

    let sent = Instant::now();
    stream.write_all(&request).await?;
    let packet = read_packet(&mut stream).await?;
    let mut body = packet.as_slice();
    if read_varint(&mut body).await? != 0 {
        return Err(invalid_packet());
    }
    let length = read_varint(&mut body).await? as usize;
    if length != body.len() {
        return Err(invalid_packet());
    }
    Ok((stream, serde_json::from_slice(body)?, sent))
}

fn public_ip(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [first, second, _, _] = ip.octets();
            first > 0 && first < 224 && !ip.is_private() && !ip.is_loopback() && !ip.is_link_local()
                && !ip.is_documentation() && !(first == 100 && (64..=127).contains(&second))
                && !(first == 198 && (18..=19).contains(&second))
        }
        IpAddr::V6(ip) => {
            let [first, second, ..] = ip.segments();
            first & 0xe000 == 0x2000 && (first, second) != (0x2001, 0xdb8) && first != 0x3fff
        }
    }
}

async fn minecraft_srv(host: &str) -> Option<(String, u16)> {
    let resolver = TokioResolver::builder_tokio().ok()?.build().ok()?;
    let query = format!("_minecraft._tcp.{}.", host.trim_end_matches('.'));
    let result = resolver.srv_lookup(query).await.ok()?;
    let record = result
        .answers()
        .iter()
        .filter_map(|record| match &record.data {
            RData::SRV(record) if record.port > 0 && !record.target.is_root() => Some(record),
            _ => None,
        })
        .min_by_key(|record| (record.priority, std::cmp::Reverse(record.weight)))?;
    Some((record.target.to_utf8(), record.port))
}

fn invalid_packet() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid Minecraft status response",
    )
}

fn write_varint(bytes: &mut Vec<u8>, mut value: u32) {
    while value >= 128 {
        bytes.push((value as u8 & 127) | 128);
        value >>= 7;
    }
    bytes.push(value as u8);
}

async fn read_varint(input: &mut (impl AsyncRead + Unpin)) -> io::Result<u32> {
    let mut value = 0;
    for shift in (0..=28).step_by(7) {
        let byte = input.read_u8().await?;
        if shift == 28 && byte > 15 {
            return Err(invalid_packet());
        }
        value |= u32::from(byte & 127) << shift;
        if byte & 128 == 0 {
            return Ok(value);
        }
    }
    Err(invalid_packet())
}

async fn read_packet(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let length = read_varint(stream).await?;
    if !(1..=MAX_PACKET_BYTES).contains(&length) {
        return Err(invalid_packet());
    }
    let mut packet = vec![0; length as usize];
    stream.read_exact(&mut packet).await?;
    Ok(packet)
}

fn append_chat(value: &Value, text: &mut String) {
    match value {
        Value::String(value) => text.push_str(value),
        Value::Array(parts) => parts.iter().for_each(|part| append_chat(part, text)),
        Value::Object(part) => {
            if let Some(value) = part
                .get("text")
                .or_else(|| part.get("fallback"))
                .or_else(|| part.get("translate"))
            {
                append_chat(value, text);
            }
            if let Some(extra) = part.get("extra") {
                append_chat(extra, text);
            }
        }
        _ => {}
    }
}

fn plain_motd(input: &str) -> String {
    let mut chars = input.chars().peekable();
    let mut output = String::new();
    let mut displayed = 0;
    while let Some(character) = chars.next() {
        if character == '§' && chars.peek().is_some_and(|code| {
            matches!(code.to_ascii_lowercase(), '0'..='9' | 'a'..='f' | 'k'..='o' | 'r' | 'x')
        }) {
            chars.next();
        } else if !character.is_control() || character == '\n' {
            output.push(character);
            displayed += 1;
            if displayed == 512 {
                break;
            }
        }
    }
    output.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn returns_java_status_and_pong_over_tcp() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let handshake = read_packet(&mut stream).await.unwrap();
            assert_eq!(handshake.first(), Some(&0));
            assert_eq!(handshake.last(), Some(&1));
            assert_eq!(read_packet(&mut stream).await.unwrap(), [0]);
            let pong = read_packet(&mut stream).await.unwrap();
            assert_eq!(pong[0], 1);
            assert_eq!(pong.len(), 9);

            let json = serde_json::json!({
                "description": { "text": "§bSolace test", "extra": [{ "text": "\nWelcome!" }] },
                "players": { "online": 1240, "max": 5000 }
            })
            .to_string();
            let mut body = vec![0];
            write_varint(&mut body, json.len() as u32);
            body.extend_from_slice(json.as_bytes());
            let mut response = Vec::new();
            write_varint(&mut response, body.len() as u32);
            response.extend(body);
            stream.write_all(&response).await.unwrap();

            tokio::time::sleep(Duration::from_millis(20)).await;
            stream.write_u8(pong.len() as u8).await.unwrap();
            stream.write_all(&pong).await.unwrap();
        });

        let status = ping_server(address).await.unwrap().unwrap();
        server.await.unwrap();
        assert_eq!(status.motd, "Solace test\nWelcome!");
        assert_eq!(status.online_players, Some(1240));
        assert_eq!(status.max_players, Some(5000));
        assert!(status.latency_ms >= 20);
    }

    #[tokio::test]
    async fn reports_unavailable_servers_and_rejects_invalid_addresses() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            // The first VarInt claims the response is larger than the allowed packet size.
            let mut header = Vec::new();
            write_varint(&mut header, MAX_PACKET_BYTES + 1);
            stream.write_all(&header).await.unwrap();
        });
        assert!(ping_server(address).await.unwrap().is_none());
        server.await.unwrap();
        assert!(ping_server("https://example.com".into()).await.is_err());
        assert!(ServerAddress::parse("example.com:+25565").is_err());
        assert_eq!(
            ServerAddress::parse("[::1]:25566").unwrap().to_string(),
            "[::1]:25566"
        );
    }
}
