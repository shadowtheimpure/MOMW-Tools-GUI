//! Sign in through the Nexus website, the same way umo does.
//!
//! The app opens a connection to Nexus and picks a random id. The user signs
//! in on the Nexus page for that id, and Nexus sends the key back.

use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Error, Message, WebSocket};

use super::key::ApiKey;

/// umo's registered name. The key is for umo to use (PLAN.md §9.2).
const APP_ID: &str = "umo";
pub const WAIT: Duration = Duration::from_secs(10 * 60);
const CONNECT: Duration = Duration::from_secs(15);
const TICK: Duration = Duration::from_millis(300);
const PING: Duration = Duration::from_secs(25);

const CANCELLED: &str = "Sign-in was cancelled.";
const LOST: &str = "The connection to Nexus was lost. Try again.";

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

fn connect(url: &str) -> Result<Socket, String> {
    let fail = |why: String| format!("Couldn't connect to Nexus: {why}");
    let uri: tungstenite::http::Uri = url.parse().map_err(|_| fail("bad address".into()))?;
    let host = uri.host().unwrap_or_default().to_string();
    let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("wss") { 443 } else { 80 });
    let addrs = (host.as_str(), port).to_socket_addrs().map_err(|e| fail(e.to_string()))?;
    let mut last = "the address wasn't found".to_string();
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, CONNECT) {
            Ok(s) => {
                let _ = s.set_read_timeout(Some(CONNECT));
                let _ = s.set_write_timeout(Some(CONNECT));
                let (ws, _) = tungstenite::client_tls(url, s).map_err(|e| fail(e.to_string()))?;
                return Ok(ws);
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(fail(last))
}

/// Wake up often while waiting, so Cancel is quick.
fn short_reads(ws: &mut Socket) {
    let sock = match ws.get_mut() {
        MaybeTlsStream::Plain(s) => s,
        MaybeTlsStream::Rustls(s) => &mut s.sock,
        _ => return,
    };
    let _ = sock.set_read_timeout(Some(TICK));
}

pub fn get_key(
    server: &str,
    cancel: &AtomicBool,
    wait: Duration,
    open: &mut dyn FnMut(&str),
) -> Result<ApiKey, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let mut ws = connect(server)?;
    let hello = serde_json::json!({ "id": id, "appid": APP_ID }).to_string();
    ws.send(Message::text(hello)).map_err(|_| LOST)?;
    if cancel.load(Ordering::SeqCst) {
        return Err(CANCELLED.into());
    }
    short_reads(&mut ws);
    open(&format!("https://www.nexusmods.com/sso?id={id}&application={APP_ID}"));

    let deadline = Instant::now() + wait;
    let mut next_ping = Instant::now() + PING;
    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = ws.close(None);
            return Err(CANCELLED.into());
        }
        if Instant::now() >= deadline {
            return Err("Nexus didn't answer in time. Try again.".into());
        }
        if Instant::now() >= next_ping {
            ws.send(Message::Ping(Default::default())).map_err(|_| LOST)?;
            next_ping = Instant::now() + PING;
        }
        match ws.read() {
            Ok(Message::Text(t)) => {
                let _ = ws.close(None);
                return ApiKey::parse(t.as_str())
                    .ok_or_else(|| "Nexus sent something that isn't a key. Try again.".into());
            }
            Ok(Message::Close(_)) => return Err(LOST.into()),
            Ok(_) => {}
            Err(Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return Err(LOST.into()),
        }
    }
}
