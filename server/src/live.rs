//! Ba luồng WebSocket: hình, điều khiển, log.
use std::{
    collections::{BTreeSet, VecDeque},
    process::Stdio,
    sync::{Arc, Mutex, atomic::{AtomicUsize, Ordering}},
    time::{Duration, Instant},
};

use axum::{
    body::Bytes,
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    response::Response,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    sync::{Notify, mpsc, oneshot},
    task::JoinSet,
    time::{sleep, timeout},
};

use crate::{
    App, Machine,
    android::log_line,
    api::{Target, predicate, slim},
    device::Device,
    proc::{Result, command, run, stop},
    setup::baguette,
};

// ── Hình ────────────────────────────────────────────────────────────
const KEEPALIVE: Bytes = Bytes::from_static(&[0, 0, 0, 1, 0]); // gói rỗng: màn hình tĩnh không sinh khung, app cần biết kết nối còn sống
const QUEUE_LIMIT: usize = 12;

/// Hàng đợi giữa bộ mã hoá và mạng.
#[derive(Default)]
pub struct Pipe {
    queue: Mutex<VecDeque<Bytes>>,
    ready: Notify,
}
impl Pipe {
    pub fn full(&self) -> bool {
        self.queue.lock().unwrap().len() >= QUEUE_LIMIT
    }
    pub fn clear(&self) {
        self.queue.lock().unwrap().clear();
    }
    fn add(&self, packet: Bytes) {
        self.queue.lock().unwrap().push_back(packet);
        self.ready.notify_one();
    }
    pub fn push(&self, tag: u8, body: &[u8]) {
        let mut p = Vec::with_capacity(body.len() + 5);
        p.extend((body.len() as u32 + 1).to_be_bytes());
        p.push(tag);
        p.extend(body);
        self.add(p.into());
    }
}

pub async fn video(State(app): State<Arc<App>>, Target(dev): Target, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(async move |ws| {
        let (top, pipe) = ((app.opt.max_bitrate * 1e6) as u64, Pipe::default());
        let r = match dev {
            Machine::Ios(d) => stream(d, ws, top).await,
            Machine::Android(p) => deliver(ws, &pipe, p.film(&pipe, top)).await,
        };
        if let Err(e) = r {
            eprintln!("video: {e}");
        }
    })
}

async fn stream(dev: Arc<Device>, ws: WebSocket, top: u64) -> Result<()> {
    let mut child = command(baguette())
        .args(["stream", "--udid", &dev.udid, "--format", "avcc", "--fps", "60", "--bitrate", &top.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let (mut stdin, stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
    let pipe = Pipe::default();
    let pump = async {
        let mut out = BufReader::with_capacity(256 * 1024, stdout);
        let (mut rate, mut skipping, mut calm) = (top, false, Instant::now());
        loop {
            let n = out.read_u32().await? as usize;
            if n == 0 || n > 32 * 1024 * 1024 {
                break;
            }
            let mut packet = vec![0; 4 + n];
            packet[..4].copy_from_slice(&(n as u32).to_be_bytes());
            out.read_exact(&mut packet[4..]).await?;
            let mut wish = None;
            match packet[4] {
                3 => {
                    // Mạng chậm: bỏ khung cho tới khung khoá kế tiếp và giảm bitrate, thay vì để trễ dồn lại.
                    if !skipping && pipe.full() {
                        (skipping, calm) = (true, Instant::now());
                        rate = (rate / 2).max(1_000_000);
                        wish = Some(format!("{}\n{}\n", json!({"cmd": "set_bitrate", "bps": rate}), json!({"cmd": "force_idr"})));
                    } else if !skipping && rate < top && calm.elapsed() > Duration::from_secs(10) {
                        (rate, calm) = ((rate * 5 / 4).min(top), Instant::now());
                        wish = Some(format!("{}\n", json!({"cmd": "set_bitrate", "bps": rate})));
                    }
                }
                2 => skipping = false,
                4 => dev.guess_size(&packet[5..]),
                _ => {}
            }
            if let Some(w) = wish {
                let _ = stdin.write_all(w.as_bytes()).await;
            }
            if !(skipping && packet[4] == 3) {
                pipe.add(packet.into());
            }
        }
        Ok(())
    };
    let done = deliver(ws, &pipe, pump).await;
    stop(&mut child, libc::SIGTERM, 3).await;
    done
}

/// Gửi hình cho tới khi hết nguồn, mất mạng hoặc app đóng.
async fn deliver(ws: WebSocket, pipe: &Pipe, pump: impl Future<Output = Result<()>>) -> Result<()> {
    let (mut sink, mut source) = ws.split();
    let send = async {
        loop {
            if timeout(Duration::from_secs(2), pipe.ready.notified()).await.is_err() && sink.send(Message::Binary(KEEPALIVE)).await.is_err() {
                return;
            }
            loop {
                let Some(p) = pipe.queue.lock().unwrap().pop_front() else { break };
                if sink.send(Message::Binary(p)).await.is_err() {
                    return;
                }
            }
        }
    };
    let listen = async { while let Some(Ok(_)) = source.next().await {} };
    tokio::select! { r = pump => r, _ = send => Ok(()), _ = listen => Ok(()) }
}

// ── Điều khiển: [tag][JSON] ─────────────────────────────────────────
const BLOCKED: &str = "Device Hub của Xcode đang chiếm máy ảo này.";

fn edge(b: &Value) -> Option<&'static str> {
    ["left", "top", "bottom", "right"].get((b["edge"].as_u64()?.checked_sub(1)?) as usize).copied()
}
fn key(usage: u64) -> Option<String> {
    Some(match usage {
        0x04..=0x1D => format!("Key{}", (b'A' + (usage - 4) as u8) as char),
        0x28 => "Enter".into(),
        0x29 => "Escape".into(),
        0x2A => "Backspace".into(),
        0x2B => "Tab".into(),
        0x2C => "Space".into(),
        0x4F => "ArrowRight".into(),
        0x50 => "ArrowLeft".into(),
        0x51 => "ArrowDown".into(),
        0x52 => "ArrowUp".into(),
        _ => return None,
    })
}
fn modifier(usage: u64) -> Option<&'static str> {
    ["control", "shift", "option", "command"].get((usage.checked_sub(0xE0).filter(|u| *u < 8)? % 4) as usize).copied()
}

/// Số điện thoại đang điều khiển máy ảo.
pub static DRIVERS: AtomicUsize = AtomicUsize::new(0);
struct Counted;
impl Counted {
    fn new() -> Self {
        DRIVERS.fetch_add(1, Ordering::Relaxed);
        Self
    }
}
impl Drop for Counted {
    fn drop(&mut self) {
        DRIVERS.fetch_sub(1, Ordering::Relaxed);
    }
}

pub async fn control(Target(dev): Target, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(64 * 1024).on_upgrade(move |ws| drive(dev, ws))
}

struct Driver {
    dev: Machine,
    held: BTreeSet<&'static str>, // phím bổ trợ đang giữ
    finger: Option<(u8, Value)>,  // chạm dở dang, để nhả nếu mất kết nối giữa chừng
    jobs: JoinSet<()>,
}
type Reply = Option<oneshot::Receiver<Value>>;

impl Driver {
    /// None: gói sai định dạng, bỏ qua.
    async fn handle(&mut self, tag: u8, b: &Value) -> Option<Reply> {
        if matches!(tag, 3 | 5) {
            self.finger = (b["type"] != "end").then(|| {
                let mut up = b.clone();
                up["type"] = json!("end");
                (tag, up)
            });
        }
        if let (6, Some(m)) = (tag, b["usage"].as_u64().and_then(modifier)) {
            if b["type"] == "down" { self.held.insert(m) } else { self.held.remove(m) };
            return Some(None);
        }
        let dev = match &self.dev {
            Machine::Ios(d) => d.clone(),
            Machine::Android(p) => {
                let Err(failed) = p.handle(tag, b, &self.held).await? else { return Some(None) };
                let (tx, rx) = oneshot::channel();
                let _ = tx.send(json!({"ok": false, "error": failed.message}));
                return Some(Some(rx));
            }
        };
        let post = async |m: Value| dev.hand.post(&m).await.ok();
        let phase = || Some(match b["type"].as_str()? { "begin" => "down", "move" => "move", "end" => "up", _ => return None });
        Some(match tag {
            3 | 5 => {
                let (phase, s, n) = (phase()?, dev.screen(), if tag == 3 { 1 } else { 2 });
                if phase == "move" && dev.hand.pending() > 30 {
                    return Some(None);
                }
                let mut m = json!({"type": format!("touch{n}-{phase}"), "width": s.width, "height": s.height});
                for k in if n == 1 { &["x", "y"][..] } else { &["x1", "y1", "x2", "y2"] } {
                    m[k] = json!(b[k].as_f64()? * if k.starts_with('x') { s.width } else { s.height });
                }
                if let (1, Some(e)) = (n, edge(b)) {
                    m["edge"] = json!(e);
                }
                post(m).await
            }
            4 => {
                let name = match b["button"].as_str()? { "home" => "home", "app_switcher" => "app-switcher", "lock" => "lock", _ => return None };
                post(json!({"type": "button", "button": name})).await
            }
            6 => {
                match key(b["usage"].as_u64()?).filter(|_| b["type"] == "down") {
                    Some(code) => post(json!({"type": "key", "code": code, "modifiers": self.held})).await,
                    None => None,
                }
            }
            7 => {
                let value = b["orientation"].as_str()?.replace('_', "-");
                if ["portrait", "landscape-left", "landscape-right", "portrait-upside-down"].contains(&value.as_str()) {
                    self.jobs.spawn(async move {
                        if let Err(e) = run(baguette()).args(["orientation", "--udid", &dev.udid, &value]).output().await {
                            eprintln!("rotate: {e}");
                        }
                        // App xoay có hiệu ứng, xem lại hai lần.
                        for wait in [300, 700] {
                            sleep(Duration::from_millis(wait)).await;
                            dev.refresh(Duration::ZERO).await;
                        }
                    });
                }
                None
            }
            0x0C => post(json!({"type": "button", "button": "software-keyboard"})).await,
            _ => None,
        })
    }
}

async fn drive(dev: Machine, ws: WebSocket) {
    let _counted = Counted::new();
    let (mut sink, mut source) = ws.split();
    let (out, mut outbox) = mpsc::unbounded_channel::<Message>();
    let writer = tokio::spawn(async move {
        while let Some(m) = outbox.recv().await {
            if sink.send(m).await.is_err() {
                break;
            }
        }
    });
    let mut d = Driver { dev: dev.clone(), held: BTreeSet::new(), finger: None, jobs: JoinSet::new() };
    // Khởi động sẵn, để cú chạm đầu không phải chờ.
    let me = match &dev {
        Machine::Ios(i) => {
            let _ = i.hand.warm().await;
            let probe = i.clone();
            d.jobs.spawn(async move {
                probe.check_blocked().await;
            });
            i.join(out.clone())
        }
        Machine::Android(p) => {
            let _ = p.warm().await;
            p.join(out.clone())
        }
    };
    let blocked = |dev: &Machine| matches!(dev, Machine::Ios(d) if d.blocked());

    while let Some(Ok(m)) = source.next().await {
        let Message::Binary(data) = m else { continue };
        let Some((&tag, body)) = data.split_first() else { continue };
        let body = if body.is_empty() { json!({}) } else { serde_json::from_slice(body).unwrap_or(Value::Null) };
        if !body.is_object() {
            continue;
        }
        let Some(reply) = d.handle(tag, &body).await else { continue };
        if let Some(ack) = body.get("ack").cloned() {
            let (dev, out) = (dev.clone(), out.clone());
            d.jobs.spawn(async move {
                let r = match reply { Some(rx) => rx.await.unwrap_or(Value::Null), None => json!({"ok": true}) };
                let ok = r["ok"] == true && !blocked(&dev);
                let mut a = json!({"ack": ack, "ok": ok});
                if !ok {
                    a["error"] = json!(if blocked(&dev) { BLOCKED } else { r["error"].as_str().unwrap_or("Lỗi điều khiển") });
                }
                let mut packet = vec![0x84];
                packet.extend(a.to_string().bytes());
                let _ = out.send(Message::Binary(packet.into()));
            });
        }
        while d.jobs.try_join_next().is_some() {}
    }
    match &dev {
        Machine::Ios(d) => d.leave(me),
        Machine::Android(p) => p.leave(me),
    }
    if let Some((tag, up)) = d.finger.take() {
        d.handle(tag, &up).await;
    }
    writer.abort();
}

// ── Log ─────────────────────────────────────────────────────────────
pub async fn logs(Target(dev): Target, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(async move |mut ws| {
        let text = |v: Value| Message::Text(v.to_string().into());
        type Parse = fn(&[u8]) -> Option<Value>;
        let source = async {
            Ok(match &dev {
                Machine::Ios(d) => {
                    let app = d.foreground(Duration::ZERO).await?;
                    let mut log = command("xcrun");
                    log.args(["simctl", "spawn", &d.udid, "log", "stream", "--style", "ndjson", "--level", "debug", "--predicate", &predicate(&app.process)]);
                    (app.bundle.unwrap_or(app.process), log.stdout(Stdio::piped()).spawn()?, slim as Parse)
                }
                Machine::Android(p) => {
                    let app = p.front().await?;
                    let log = p.follow_log(&app).await?;
                    (app.package, log, (|l| log_line(&String::from_utf8_lossy(l))) as Parse)
                }
            })
        };
        let (app, mut child, parse) = match Result::from(source.await) {
            Ok(s) => s,
            Err(e) => {
                let _ = ws.send(text(json!({"error": e.message}))).await;
                let _ = ws.send(Message::Close(None)).await;
                return;
            }
        };
        if ws.send(text(json!({"app": app}))).await.is_err() {
            return;
        }
        let mut lines = BufReader::new(child.stdout.take().unwrap());
        let (mut sink, mut source) = ws.split();
        let (tx, mut rx) = mpsc::channel::<Value>(2000);
        let pump = async {
            let mut buf = Vec::new();
            while matches!(lines.read_until(b'\n', &mut buf).await, Ok(n) if n > 0) {
                if let Some(e) = parse(&buf) {
                    let _ = tx.try_send(e); // mạng chậm thì bỏ bớt
                }
                buf.clear();
            }
        };
        let send = async {
            while let Some(e) = rx.recv().await {
                if sink.send(text(e)).await.is_err() {
                    break;
                }
            }
        };
        let listen = async { while let Some(Ok(_)) = source.next().await {} };
        tokio::select! { _ = pump => {}, _ = send => {}, _ = listen => {} }
        stop(&mut child, libc::SIGTERM, 3).await;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_codes() {
        assert_eq!(key(0x04).as_deref(), Some("KeyA"));
        assert_eq!(key(0x1D).as_deref(), Some("KeyZ"));
        assert_eq!(key(0x1E), None);
        assert_eq!((modifier(0xE3), modifier(0xE7), modifier(0xE1), modifier(0xE8), modifier(3)), (Some("command"), Some("command"), Some("shift"), None, None));
        assert_eq!(edge(&json!({"edge": 3})), Some("bottom"));
        assert_eq!((edge(&json!({"edge": 0})), edge(&json!({"edge": 5})), edge(&json!({}))), (None, None, None));
    }
}
