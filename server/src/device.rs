//! Một máy ảo: cảm ứng, app đang mở, hướng màn hình.
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use axum::extract::ws::Message;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Child,
    sync::{Mutex as AsyncMutex, Notify, mpsc, oneshot},
    task::AbortHandle,
    time::{sleep, timeout},
};

use crate::{
    proc::{Error, Result, command, run, simctl, stop},
    setup::baguette,
};

const LOST: &str = "Kết nối tới máy ảo bị ngắt";

// ── Một tiến trình `baguette input`: mỗi dòng JSON vào, một dòng trả lời ra ──
#[derive(Default)]
struct Waiting {
    closed: bool,
    queue: VecDeque<oneshot::Sender<Value>>,
}
struct Conn {
    lines: mpsc::UnboundedSender<Vec<u8>>,
    waiting: Mutex<Waiting>,
    quit: Notify,
}
impl Conn {
    /// Xếp hàng và gửi trong cùng một khoá, để câu trả lời không bao giờ lệch hàng.
    fn post(&self, msg: &Value) -> oneshot::Receiver<Value> {
        let (tx, rx) = oneshot::channel();
        let mut line = msg.to_string().into_bytes();
        line.push(b'\n');
        let mut w = self.waiting.lock().unwrap();
        if w.closed || self.lines.send(line).is_err() {
            let _ = tx.send(json!({"ok": false, "error": LOST}));
        } else {
            w.queue.push_back(tx);
        }
        rx
    }
    fn close(&self) {
        let mut w = self.waiting.lock().unwrap();
        w.closed = true;
        for tx in w.queue.drain(..) {
            let _ = tx.send(json!({"ok": false, "error": LOST}));
        }
        self.quit.notify_one();
    }
}

pub struct Line {
    udid: String,
    touch: bool,
    conn: Mutex<Option<Arc<Conn>>>,
    making: AsyncMutex<()>,
}
impl Line {
    fn new(udid: &str, touch: bool) -> Self {
        Self { udid: udid.into(), touch, conn: Mutex::default(), making: AsyncMutex::default() }
    }
    fn current(&self) -> Option<Arc<Conn>> {
        self.conn.lock().unwrap().clone().filter(|c| !c.waiting.lock().unwrap().closed)
    }
    async fn ensure(&self) -> Result<Arc<Conn>> {
        let _making = self.making.lock().await;
        if let Some(c) = self.current() {
            return Ok(c);
        }
        let mut child = command(baguette()).args(["input", "--udid", &self.udid]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let (mut stdin, stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (lines, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let conn = Arc::new(Conn { lines, waiting: Mutex::default(), quit: Notify::new() });
        tokio::spawn(async move {
            while let Some(line) = rx.recv().await {
                if stdin.write_all(&line).await.is_err() {
                    break;
                }
            }
        });
        let c = conn.clone();
        tokio::spawn(async move {
            let mut out = BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                tokio::select! {
                    _ = c.quit.notified() => break,
                    r = out.read_until(b'\n', &mut buf) => if !matches!(r, Ok(n) if n > 0) { break },
                }
                if let Some(tx) = c.waiting.lock().unwrap().queue.pop_front() {
                    let _ = tx.send(serde_json::from_slice(&buf).unwrap_or(Value::Null));
                }
            }
            c.close();
            stop(&mut child, libc::SIGTERM, 3).await;
        });
        if self.touch {
            // Cú chạm đầu của mỗi tiến trình mới hay bị mất. Nhấc một ngón không tồn tại để làm nóng trước.
            let warm = conn.post(&json!({"type": "touch1-up", "x": 1, "y": 1, "width": 402, "height": 874}));
            let _ = timeout(Duration::from_secs(5), warm).await;
            sleep(Duration::from_millis(300)).await;
        }
        *self.conn.lock().unwrap() = Some(conn.clone());
        Ok(conn)
    }
    pub async fn warm(&self) -> Result<()> {
        self.ensure().await.map(drop)
    }
    /// Số lệnh chưa được trả lời.
    pub fn pending(&self) -> usize {
        self.current().map_or(0, |c| c.waiting.lock().unwrap().queue.len())
    }
    /// Gửi ngay, trả về chỗ nhận câu trả lời. Thứ tự gửi được giữ nguyên.
    pub async fn post(&self, msg: &Value) -> Result<oneshot::Receiver<Value>> {
        Ok(self.ensure().await?.post(msg))
    }
    pub async fn ask(&self, msg: &Value, limit: Duration) -> Result<Value> {
        let conn = self.ensure().await?;
        match timeout(limit, conn.post(msg)).await {
            Ok(r) => Ok(r.unwrap_or(Value::Null)),
            Err(_) => {
                conn.close(); // câu trả lời đến muộn sẽ lệch hàng, nên bỏ cả tiến trình
                Err(Error::command("Simulator không trả lời"))
            }
        }
    }
    /// Gửi lệnh và báo lỗi nếu máy ảo từ chối.
    pub async fn must(&self, msg: &Value, limit: Duration, fallback: &str) -> Result<()> {
        let r = self.ask(msg, limit).await?;
        if r["ok"] == true { Ok(()) } else { Err(Error::command(r["error"].as_str().unwrap_or(fallback))) }
    }
    pub fn close(&self) {
        if let Some(c) = self.conn.lock().unwrap().take() {
            c.close();
        }
    }
}

// ── Máy ảo ──────────────────────────────────────────────────────────
#[derive(Clone)]
pub struct Screen {
    pub width: f64,
    pub height: f64,
    pub pixels: Option<(u64, u64)>,
    pub orientation: String,
    pid: Option<i32>,
    seen: Option<Instant>,
}
pub struct Foreground {
    pub pid: i32,
    pub bundle: Option<String>,
    pub process: String,
}
pub struct Recording {
    pub child: Child,
    pub dir: TempDir,
    pub file: PathBuf,
}
pub type Outbox = mpsc::UnboundedSender<Message>;

/// Những app đang điều khiển máy này. Còn người xem thì còn theo dõi hướng màn hình.
#[derive(Default)]
pub struct Audience {
    viewers: Mutex<HashMap<u64, Outbox>>,
    next: AtomicU64,
    poller: Mutex<Option<AbortHandle>>,
}
impl Audience {
    pub fn join(&self, out: Outbox, hello: Option<Message>, poll: impl Future<Output = ()> + Send + 'static) -> u64 {
        if let Some(m) = hello {
            let _ = out.send(m);
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.viewers.lock().unwrap().insert(id, out);
        self.poller.lock().unwrap().get_or_insert_with(|| tokio::spawn(poll).abort_handle());
        id
    }
    pub fn leave(&self, id: u64) {
        let mut viewers = self.viewers.lock().unwrap();
        viewers.remove(&id);
        if viewers.is_empty() {
            self.stop_polling();
        }
    }
    pub fn stop_polling(&self) {
        if let Some(p) = self.poller.lock().unwrap().take() {
            p.abort();
        }
    }
    pub fn tell(&self, m: Option<Message>) {
        if let Some(m) = m {
            for v in self.viewers.lock().unwrap().values() {
                let _ = v.send(m.clone());
            }
        }
    }
}

pub struct Device {
    pub udid: String,
    /// Cảm ứng, phím, nút.
    pub hand: Line,
    /// Hỏi app đang mở và hướng màn hình; tách riêng để không làm chậm cảm ứng.
    eye: Line,
    screen: Mutex<Screen>,
    looking: AsyncMutex<()>,
    blocked: AtomicBool,
    audience: Audience,
    pub recording: AsyncMutex<Option<Recording>>,
}

impl Device {
    pub fn new(udid: String) -> Self {
        Self {
            hand: Line::new(&udid, true),
            eye: Line::new(&udid, false),
            screen: Mutex::new(Screen { width: 402.0, height: 874.0, pixels: None, orientation: "portrait".into(), pid: None, seen: None }),
            udid,
            looking: AsyncMutex::default(),
            blocked: AtomicBool::new(false),
            audience: Audience::default(),
            recording: AsyncMutex::default(),
        }
    }
    pub fn screen(&self) -> Screen {
        self.screen.lock().unwrap().clone()
    }

    /// Cập nhật app đang mở, cỡ và hướng màn hình.
    async fn look(&self, max_age: Duration) -> Result<()> {
        let _looking = self.looking.lock().await;
        let now = self.screen();
        if now.seen.is_some_and(|t| t.elapsed() < max_age) {
            return Ok(());
        }
        let r = self.eye.ask(&json!({"type": "describe_ui", "x": now.width / 2.0, "y": now.height / 2.0}), Duration::from_secs(15)).await?;
        let (tree, screen) = (&r["tree"], &r["tree"]["screen"]);
        let (Some(width), Some(height)) = (screen["width"].as_f64(), screen["height"].as_f64()) else {
            return Err(Error::command("Chưa xác định được app đang mở"));
        };
        let px = &screen["target"]["pixelSize"];
        let mut s = self.screen.lock().unwrap();
        // nodeId = ax1:<udid>:<pid>:...
        s.pid = tree["nodeId"].as_str().and_then(|n| n.split(':').nth(2)).and_then(|p| p.parse().ok());
        (s.width, s.height) = (width, height);
        s.pixels = px["width"].as_f64().zip(px["height"].as_f64()).map(|(w, h)| (w as u64, h as u64));
        s.orientation = screen["orientation"].as_str().unwrap_or("portrait").replace('-', "_");
        s.seen = Some(Instant::now());
        Ok(())
    }

    pub async fn foreground(&self, max_age: Duration) -> Result<Foreground> {
        self.look(max_age).await?;
        let pid = self.screen().pid.ok_or_else(|| Error::command("Chưa xác định được app đang mở"))?;
        let path = run("ps").args(["-o", "comm=", "-p", &pid.to_string()]).lenient().text().await?;
        let path = Path::new(path.trim());
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(Error::command("App vừa đóng"));
        };
        let bundle = plist::Value::from_file(dir.join("Info.plist")).ok();
        let bundle = bundle.as_ref().and_then(|v| v.as_dictionary()?.get("CFBundleIdentifier")?.as_string()).map(str::to_owned);
        Ok(Foreground { pid, bundle, process: name.to_string_lossy().into_owned() })
    }

    /// Device Hub gắn vào thì nút Home, khoá... không ăn, còn cảm ứng tuỳ lúc.
    pub async fn check_blocked(&self) -> bool {
        let out = simctl().args(["spawn", &self.udid, "notifyutil", "-g", "com.apple.coredevice.dtuhidd.active"]).lenient().text().await;
        let blocked = out.is_ok_and(|t| t.split_whitespace().last() == Some("1"));
        self.blocked.store(blocked, Ordering::Relaxed);
        blocked
    }
    pub fn blocked(&self) -> bool {
        self.blocked.load(Ordering::Relaxed)
    }

    // Người đang điều khiển: báo cỡ và hướng màn hình khi thay đổi.
    pub fn join(self: &Arc<Self>, out: Outbox) -> u64 {
        let dev = self.clone();
        self.audience.join(out, self.config(), async move {
            loop {
                dev.refresh(Duration::from_secs(2)).await;
                sleep(Duration::from_secs(2)).await;
            }
        })
    }
    pub fn leave(&self, id: u64) {
        self.audience.leave(id);
    }
    fn config(&self) -> Option<Message> {
        let s = self.screen();
        let (width, height) = s.pixels?;
        let mut body = vec![0x82];
        body.extend(json!({"width": width, "height": height, "orientation": s.orientation}).to_string().bytes());
        Some(Message::Binary(body.into()))
    }
    pub async fn refresh(&self, max_age: Duration) {
        let before = self.screen();
        let _ = self.look(max_age).await;
        let after = self.screen();
        if (before.pixels, before.orientation) != (after.pixels, after.orientation) {
            self.audience.tell(self.config());
        }
    }
    /// Biết cỡ màn hình ngay từ ảnh đầu, không chờ look() vốn có thể mất vài giây.
    pub fn guess_size(&self, jpeg: &[u8]) {
        if self.screen().pixels.is_some() {
            return;
        }
        if let Some((w, h)) = jpeg_size(jpeg) {
            let mut s = self.screen.lock().unwrap();
            s.pixels = Some((w, h));
            (s.width, s.height) = (w as f64 / 3.0, h as f64 / 3.0);
            drop(s);
            self.audience.tell(self.config());
        }
    }

    /// Nối lại với dịch vụ cảm ứng mới ở lần dùng kế tiếp.
    pub fn disconnect(&self) {
        self.hand.close();
        self.eye.close();
    }
    pub async fn close(&self) {
        self.audience.stop_polling();
        if let Some(mut r) = self.recording.lock().await.take() {
            stop(&mut r.child, libc::SIGINT, 3).await;
        }
        self.disconnect();
    }
}

fn jpeg_size(b: &[u8]) -> Option<(u64, u64)> {
    let word = |i: usize| Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]) as usize);
    let mut i = 2;
    while *b.get(i)? == 0xFF {
        if (0xC0..=0xC3).contains(b.get(i + 1)?) {
            return Some((word(i + 7)? as u64, word(i + 5)? as u64));
        }
        i += 2 + word(i + 2)?;
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn jpeg_size() {
        let b = [0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 2, 0xFF, 0xC0, 0, 17, 8, 0x0A, 0x3E, 0x04, 0xB6, 3];
        assert_eq!(super::jpeg_size(&b), Some((1206, 2622)));
        for n in 0..b.len() - 2 {
            assert_eq!(super::jpeg_size(&b[..n]), None); // ảnh cụt không được làm sập server
        }
    }
}
