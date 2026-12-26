//! Máy ảo Android: `adb` và `emulator` của Android SDK, hình và cảm ứng qua scrcpy-server.
use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    process::Stdio,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    time::{Duration, Instant},
};

use axum::extract::ws::Message;
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    process::{Child, Command},
    sync::{Mutex as AsyncMutex, Notify, mpsc, oneshot},
    time::{sleep, timeout},
};

use crate::{
    LINUX,
    device::{Audience, Outbox, Recording},
    live::Pipe,
    proc::{Error, Result, Run, command, run},
    setup::{data, hex},
};

// Giao thức của scrcpy là nội bộ và đổi theo phiên bản, nên ghim đúng bản này.
const VERSION: &str = "5.2";
const SHA256: &str = "24c077cb675b72adfa759e9d46a561585201a999fba172e196de85c71aae7e56";
const JAR: &str = "/data/local/tmp/remote-simulator.jar";
const VIDEO: &str = "/data/local/tmp/remote-simulator.mp4";
const DONE: &str = "[xong]";
const NO_APP: &str = "Chưa xác định được app đang mở";

struct Sdk {
    adb: PathBuf,
    emulator: PathBuf,
    avds: PathBuf,
}
/// None nếu máy này chưa cài Android SDK; khi đó chỉ có máy ảo iOS.
fn sdk() -> Option<&'static Sdk> {
    static SDK: OnceLock<Option<Sdk>> = OnceLock::new();
    SDK.get_or_init(|| {
        let (home, var) = (std::env::home_dir()?, |k: &str| std::env::var_os(k).map(PathBuf::from));
        let roots = [var("ANDROID_HOME"), var("ANDROID_SDK_ROOT"), Some(home.join(if LINUX { "Android/Sdk" } else { "Library/Android/sdk" }))];
        let root = roots.into_iter().flatten().find(|r| r.join("platform-tools/adb").is_file() && r.join("emulator/emulator").is_file())?;
        let avds = var("ANDROID_AVD_HOME").unwrap_or_else(|| home.join(".android/avd"));
        Some(Sdk { adb: root.join("platform-tools/adb"), emulator: root.join("emulator/emulator"), avds })
    })
    .as_ref()
}
pub fn has_sdk() -> bool {
    sdk().is_some()
}
fn adb() -> Result<Run> {
    sdk().map(|s| run(&s.adb)).ok_or_else(|| Error::command("Máy Mac này chưa có Android SDK"))
}
/// Đặt trong dấu nháy cho shell trên máy ảo.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}
fn number<T: std::str::FromStr>(s: Option<&str>) -> Option<T> {
    s?.trim().parse().ok()
}
fn find(pattern: &str, text: &str) -> Option<String> {
    Regex::new(pattern).unwrap().captures(text).map(|c| c[1].to_owned())
}

// ── Danh sách ───────────────────────────────────────────────────────
fn release(api: u32) -> String {
    match api {
        33.. => (api - 20).to_string(),
        32 => "12L".into(),
        29..=31 => (api - 19).to_string(),
        28 => "9".into(),
        _ => format!("API {api}"),
    }
}
/// Máy ảo đang chạy: tên AVD → số hiệu của adb. Số hiệu đổi theo mỗi lần bật nên không dùng làm mã.
async fn running() -> HashMap<String, String> {
    let Ok(adb_devices) = adb() else { return HashMap::new() };
    let out = adb_devices.arg("devices").text().await.unwrap_or_default();
    let names = out.lines().filter_map(|l| l.split_once('\t')).filter(|(s, state)| s.starts_with("emulator-") && *state == "device").map(async |(serial, _)| {
        let name = adb().ok()?.args(["-s", serial, "emu", "avd", "name"]).limit(5).text().await.ok()?;
        Some((name.lines().next()?.trim().to_owned(), serial.to_owned()))
    });
    futures_util::future::join_all(names).await.into_iter().flatten().collect()
}
pub async fn list() -> Vec<Value> {
    let Some(sdk) = sdk() else { return vec![] };
    let running = running().await;
    let mut found: Vec<(String, u32)> = Vec::new();
    for f in std::fs::read_dir(&sdk.avds).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if let Some(name) = name.strip_suffix(".ini").filter(|n| valid(n)) {
            let ini = std::fs::read_to_string(f.path()).unwrap_or_default();
            found.push((name.to_owned(), number(find(r"(?m)^target\s*=\s*android-(\d+)", &ini).as_deref()).unwrap_or(0)));
        }
    }
    found.sort();
    let all = found.into_iter().map(async |(name, api)| {
        let booted = match running.get(&name) { Some(s) => is_ready(s).await, None => false };
        json!({"device": format!("avd-{name}"), "name": name.replace('_', " "), "runtime": format!("Android {}", release(api)),
               "state": if booted { "Booted" } else { "Shutdown" }, "platform": "android"})
    });
    futures_util::future::join_all(all).await
}
fn valid(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)) && !name.starts_with(['.', '-'])
}
pub fn avd_name(id: &str) -> Option<&str> {
    id.strip_prefix("avd-").filter(|n| valid(n))
}
async fn is_ready(serial: &str) -> bool {
    let Ok(a) = adb() else { return false };
    a.args(["-s", serial, "shell", "getprop sys.boot_completed"]).limit(5).text().await.is_ok_and(|t| t.trim() == "1")
}

// ── Máy ảo ──────────────────────────────────────────────────────────
#[derive(Clone, PartialEq)]
struct Screen {
    width: u32,
    height: u32,
    scale: f64,
    /// Tư thế gốc của máy là nằm ngang, như máy tính bảng.
    wide: bool,
}
pub struct Front {
    pub package: String,
    pid: u32,
    uid: u32,
}
pub struct Phone {
    pub id: String,
    name: String,
    serial: Mutex<Option<(String, Instant)>>,
    screen: Mutex<Option<Screen>>,
    hand: Mutex<Option<Arc<Hand>>>,
    /// Chỉ một việc bật máy hoặc mở phiên điều khiển được chạy mỗi lúc.
    starting: AsyncMutex<()>,
    connecting: AsyncMutex<()>,
    audience: Audience,
    cpu: Mutex<Option<(u32, f64, f64)>>,
    pub recording: AsyncMutex<Option<Recording>>,
}

impl Phone {
    pub fn new(name: &str) -> Result<Self> {
        if !sdk().is_some_and(|s| s.avds.join(format!("{name}.ini")).is_file()) {
            return Err(Error::http(axum::http::StatusCode::NOT_FOUND, "Không có simulator này"));
        }
        Ok(Self {
            id: format!("avd-{name}"),
            name: name.into(),
            serial: Mutex::default(),
            screen: Mutex::default(),
            hand: Mutex::default(),
            starting: AsyncMutex::default(),
            connecting: AsyncMutex::default(),
            audience: Audience::default(),
            cpu: Mutex::default(),
            recording: AsyncMutex::default(),
        })
    }

    async fn find_serial(&self) -> Option<String> {
        if let Some((s, _)) = self.serial.lock().unwrap().clone().filter(|(_, t)| t.elapsed() < Duration::from_secs(3)) {
            return Some(s);
        }
        let found = running().await.remove(&self.name);
        *self.serial.lock().unwrap() = found.clone().map(|s| (s, Instant::now()));
        found
    }
    async fn adb(&self) -> Result<Run> {
        let serial = self.find_serial().await.ok_or_else(|| Error::command("Máy ảo Android chưa bật"))?;
        Ok(adb()?.args(["-s", &serial]))
    }
    /// Chạy một câu lệnh shell trên máy ảo. Mọi giá trị từ ngoài phải qua `quote` hoặc được kiểm tra trước.
    async fn shell(&self, script: &str) -> Result<String> {
        // Dấu kết thúc cho biết câu lệnh đã thật sự chạy: adb mất kết nối cũng chỉ trả về rỗng như một lệnh không in gì.
        let out = self.adb().await?.args(["shell", &format!("{script}\necho {DONE}")]).lenient().text().await?;
        out.trim_end().strip_suffix(DONE).map(str::to_owned).ok_or_else(|| Error::command("Máy ảo Android không trả lời"))
    }

    pub async fn boot(&self) -> Result<()> {
        let _starting = self.starting.lock().await;
        let mut child = None;
        if self.find_serial().await.is_none() {
            let sdk = sdk().ok_or_else(|| Error::command("Máy Mac này chưa có Android SDK"))?;
            std::fs::create_dir_all(data())?;
            let log = std::fs::File::create(data().join("emulator.log"))?;
            // Nhóm tiến trình riêng: máy ảo vẫn chạy khi server dừng, giống máy ảo iOS.
            // systemd dừng mọi tiến trình của dịch vụ, nên máy ảo phải nằm ngoài dịch vụ đó.
            let mut emulator = if LINUX && std::env::var_os(crate::service::BACKGROUND).is_some() {
                let mut c = Command::new("systemd-run");
                c.args(["--user", "--scope", "--quiet"]).arg(&sdk.emulator);
                c
            } else {
                Command::new(&sdk.emulator)
            };
            // Linux không có màn hình thì không dùng được card đồ hoạ.
            let screen = !LINUX || ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|k| std::env::var_os(k).is_some());
            let spawned = emulator
                .args(["-avd", &self.name, "-no-window", "-no-audio", "-no-boot-anim", "-gpu", if screen { "host" } else { "swiftshader_indirect" }])
                .stdin(Stdio::null())
                .stdout(log.try_clone()?)
                .stderr(log)
                .process_group(0)
                .spawn()?;
            child = Some(spawned);
        }
        let begin = Instant::now();
        while begin.elapsed() < Duration::from_secs(110) {
            if let Some(s) = self.find_serial().await && is_ready(&s).await {
                return Ok(());
            }
            if let Some(c) = child.as_mut() && c.try_wait()?.is_some() {
                let log = std::fs::read_to_string(data().join("emulator.log")).unwrap_or_default();
                let why = log.lines().find_map(|l| Some(l.split_once("ERROR")?.1.trim_start_matches([' ', '|']))).unwrap_or("emulator");
                return Err(Error::command(format!("Không bật được máy ảo: {why}")));
            }
            sleep(Duration::from_millis(700)).await;
        }
        Err(Error::command("Máy ảo Android bật quá lâu, hãy thử lại"))
    }
    pub async fn shutdown(&self) -> Result<()> {
        self.close().await;
        if self.find_serial().await.is_none() {
            return Ok(());
        }
        self.adb().await?.args(["emu", "kill"]).lenient().output().await?;
        for _ in 0..60 {
            *self.serial.lock().unwrap() = None;
            if self.find_serial().await.is_none() {
                return Ok(());
            }
            sleep(Duration::from_millis(500)).await;
        }
        Err(Error::command("Không tắt được máy ảo"))
    }
    pub fn disconnect(&self) {
        if let Some(h) = self.hand.lock().unwrap().take() {
            h.quit.notify_one();
        }
    }
    pub async fn close(&self) {
        self.audience.stop_polling();
        if self.recording.lock().await.take().is_some() {
            let _ = self.shell(&format!("{STOP_VIDEO}; rm -f {VIDEO}")).await;
        }
        self.disconnect();
    }

    // ── Màn hình ────────────────────────────────────────────────────
    async fn look(&self) -> Result<Screen> {
        // Chỉ đọc màn hình số 0: khi đang phát hình, scrcpy thêm một màn hình ảo vào đầu danh sách.
        let out = self.shell("dumpsys window displays 2>/dev/null | sed -n '/mDisplayId=0/,/cur=/p' | grep -m1 cur=; wm density").await?;
        let screen = parse_screen(&out).ok_or_else(|| Error::command("Không đọc được cỡ màn hình"))?;
        *self.screen.lock().unwrap() = Some(screen.clone());
        Ok(screen)
    }
    fn config(&self) -> Option<Message> {
        let s = self.screen.lock().unwrap().clone()?;
        let mut body = vec![0x82];
        // Khung hình của Android đã xoay sẵn, app chỉ cần biết máy đang đứng hay nằm.
        let orientation = if s.width > s.height { "landscape_left" } else { "portrait" };
        body.extend(json!({"width": s.width, "height": s.height, "orientation": orientation, "scale": s.scale}).to_string().bytes());
        Some(Message::Binary(body.into()))
    }
    async fn refresh(&self) {
        let before = self.screen.lock().unwrap().clone();
        if self.look().await.is_ok_and(|now| before != Some(now)) {
            self.audience.tell(self.config());
        }
    }
    pub fn join(self: &Arc<Self>, out: Outbox) -> u64 {
        let me = self.clone();
        self.audience.join(out, self.config(), async move {
            loop {
                me.refresh().await;
                sleep(Duration::from_secs(2)).await;
            }
        })
    }
    pub fn leave(&self, id: u64) {
        self.audience.leave(id);
    }
    pub async fn screenshot(&self) -> Result<Vec<u8>> {
        self.adb().await?.args(["exec-out", "screencap", "-p"]).output().await
    }

    // ── scrcpy ──────────────────────────────────────────────────────
    /// Mở một phiên scrcpy, trả về tiến trình và ổ nối duy nhất của nó (hình hoặc điều khiển).
    async fn scrcpy(&self, options: &str) -> Result<(Child, TcpStream)> {
        let jar = server_file().await?;
        self.adb().await?.arg("push").arg(jar).arg(JAR).output().await?; // vài mili giây, và luôn đúng phiên bản
        let mut id = [0; 4];
        getrandom::fill(&mut id).map_err(|e| Error::command(e.to_string()))?;
        let id = format!("{:08x}", u32::from_be_bytes(id) >> 1);
        let serial = self.find_serial().await.ok_or_else(|| Error::command("Máy ảo Android chưa bật"))?;
        let script = format!(
            "CLASSPATH={JAR} app_process / com.genymobile.scrcpy.Server {VERSION} scid={id} log_level=warn audio=false tunnel_forward=true \
             send_device_meta=false clipboard_autosync=false cleanup=false {options}"
        );
        let mut child = command(&sdk().unwrap().adb).args(["-s", &serial, "shell", &script]).spawn()?;
        let port = self.adb().await?.args(["forward", "tcp:0", &format!("localabstract:scrcpy_{id}")]).text().await?;
        let port: u16 = number(Some(&port)).ok_or_else(|| Error::command("adb forward"))?;
        let _forward = Forward { serial, port };
        let connect = async {
            loop {
                // adb luôn nhận kết nối; chỉ khi đọc được byte chào mới chắc scrcpy đã sẵn sàng.
                let mut s = TcpStream::connect(("127.0.0.1", port)).await?;
                if matches!(s.read(&mut [0; 1]).await, Ok(1)) {
                    s.set_nodelay(true)?;
                    return Result::Ok(s);
                }
                if child.try_wait()?.is_some() {
                    return Err(Error::command("Không mở được kết nối tới máy ảo Android"));
                }
                sleep(Duration::from_millis(40)).await;
            }
        };
        let socket = timeout(Duration::from_secs(15), connect).await.unwrap_or_else(|_| Err(Error::command("Máy ảo Android không trả lời")));
        Ok((child, socket?))
    }

    /// Đọc hình cho tới khi mất kết nối. scrcpy không đổi được bitrate giữa chừng nên phải mở lại phiên.
    pub async fn film(&self, pipe: &Pipe, top: u64) -> Result<()> {
        let mut rate = top;
        loop {
            let (_child, mut s) = self.scrcpy(&format!("video=true control=false max_fps=60 video_bit_rate={rate}")).await?;
            let mut first = [0; 4];
            s.read_exact(&mut first).await?; // tên bộ mã hoá, luôn là h264
            let begin = Instant::now();
            loop {
                let mut head = [0; 12];
                // Không dùng timeout quanh read_exact: bị ngắt giữa chừng sẽ mất byte.
                tokio::select! {
                    r = s.readable() => r?,
                    // Mạng đã ổn và màn hình đang đứng yên: nâng lại chất lượng mà không ai thấy khựng.
                    _ = sleep(Duration::from_secs(3)), if rate < top && begin.elapsed() > Duration::from_secs(10) => {
                        rate = (rate * 2).min(top);
                        break;
                    }
                }
                s.read_exact(&mut head).await?;
                if head[0] & 0x80 != 0 {
                    self.refresh().await; // vừa xoay: 12 byte này là cỡ mới
                    continue;
                }
                let size = u32::from_be_bytes([head[8], head[9], head[10], head[11]]) as usize;
                if size > 32 * 1024 * 1024 {
                    return Err(Error::command("Gói hình không hợp lệ"));
                }
                let mut frame = vec![0; size];
                s.read_exact(&mut frame).await?;
                let (config, key) = (head[0] & 0x40 != 0, head[0] & 0x20 != 0);
                if !config && !key && pipe.full() {
                    // Mạng chậm: bỏ phần đang chờ và giảm bitrate, thay vì để trễ dồn lại.
                    pipe.clear();
                    rate = (rate / 2).max(1_000_000);
                    break;
                }
                let packet = if config { parameters(&frame).map(|p| (1, p)) } else { Some((if key { 2 } else { 3 }, lengths(&frame))) };
                if let Some((tag, body)) = packet {
                    pipe.push(tag, &body);
                }
            }
        }
    }

    pub async fn warm(&self) -> Result<Arc<Hand>> {
        let _connecting = self.connecting.lock().await;
        if let Some(h) = self.hand.lock().unwrap().clone().filter(|h| !h.closed.load(Ordering::Relaxed)) {
            return Ok(h);
        }
        let (child, socket) = self.scrcpy("video=false control=true").await?;
        let hand = Hand::start(child, socket);
        *self.hand.lock().unwrap() = Some(hand.clone());
        Ok(hand)
    }

    /// Một gói điều khiển từ app. None: gói sai định dạng, bỏ qua.
    pub async fn handle(self: &Arc<Self>, tag: u8, b: &Value, held: &BTreeSet<&'static str>) -> Option<Result<()>> {
        let send = async |bytes: Vec<u8>| self.warm().await?.send(bytes);
        Some(match tag {
            3 | 5 => {
                let action = match b["type"].as_str()? { "begin" => 0, "end" => 1, "move" => 2, _ => return None };
                let Some(s) = self.screen.lock().unwrap().clone() else { return Some(self.look().await.map(drop)) };
                let mut out = Vec::new();
                for (finger, x, y) in if tag == 3 { &[(1, "x", "y")][..] } else { &[(1, "x1", "y1"), (2, "x2", "y2")] } {
                    out.extend(touch(action, *finger, b[*x].as_f64()?, b[*y].as_f64()?, &s));
                }
                send(out).await
            }
            4 => {
                let code = match b["button"].as_str()? { "home" => 3, "back" => 4, "app_switcher" => 187, "lock" => 26, _ => return None };
                send(press(code, 0)).await
            }
            6 => match key(b["usage"].as_u64()?).filter(|_| b["type"] == "down") {
                Some(code) => send(press(code, meta(held))).await,
                None => Ok(()),
            },
            7 => {
                let to = b["orientation"].as_str()?;
                let landscape = to.starts_with("landscape");
                let wide = self.screen.lock().unwrap().as_ref().is_some_and(|s| s.wide);
                let turn = match (landscape == wide, to) { (true, _) => 0, (_, "landscape_right") => 3, _ => 1 };
                let done = self.shell(&format!("cmd window user-rotation lock {turn} || wm set-user-rotation lock {turn}")).await;
                let me = self.clone();
                tokio::spawn(async move {
                    for wait in [300, 700] {
                        sleep(Duration::from_millis(wait)).await;
                        me.refresh().await;
                    }
                });
                done.map(drop)
            }
            _ => Ok(()),
        })
    }

    // ── Nhập chữ ────────────────────────────────────────────────────
    pub async fn clipboard(&self, text: &str, paste: bool) -> Result<()> {
        self.warm().await?.clipboard(text, paste).await
    }
    pub async fn type_text(&self, text: &str) -> Result<()> {
        // Chữ không dấu thì gõ thẳng: không đụng tới bảng nhớ và không hiện ô "đã sao chép" của Android.
        if text.len() <= 300 && text.bytes().all(|c| matches!(c, b' '..=b'~' | b'\n')) {
            let mut m = vec![1];
            m.extend((text.len() as u32).to_be_bytes());
            m.extend(text.bytes());
            return self.warm().await?.send(m);
        }
        self.clipboard(text, true).await
    }
    pub async fn keyboard(&self) -> Result<bool> {
        Ok(self.shell("settings get secure show_ime_with_hard_keyboard").await?.trim() == "1")
    }
    pub async fn set_keyboard(&self, on: bool) -> Result<()> {
        self.shell(&format!("settings put secure show_ime_with_hard_keyboard {}", on as u8)).await.map(drop)
    }

    // ── App ─────────────────────────────────────────────────────────
    pub async fn front(&self) -> Result<Front> {
        let out = self.shell("dumpsys activity activities 2>/dev/null | grep -m1 -E 'ResumedActivity'").await?;
        let package = find(r" u\d+ ([\w.]+)/", &out).ok_or_else(|| Error::command(NO_APP))?;
        let out = self.shell(&format!("P=$(pidof -s {package}) && echo $P && stat -c %u /proc/$P")).await?;
        let mut n = out.lines();
        let (Some(pid), Some(uid)) = (number(n.next()), number(n.next())) else { return Err(Error::command("App vừa đóng")) };
        Ok(Front { package, pid, uid })
    }
    pub async fn stats(&self) -> Result<Value> {
        let app = self.front().await?;
        let sample = async || -> Result<(f64, f64)> {
            let out = self.shell(&format!("cat /proc/{}/stat /proc/uptime", app.pid)).await?;
            parse_cpu(&out).ok_or_else(|| Error::command("App vừa đóng"))
        };
        let last = self.cpu.lock().unwrap().filter(|(pid, ..)| *pid == app.pid).map(|(_, t, at)| (t, at));
        let (ticks, at) = match last {
            Some(l) => l,
            None => {
                let l = sample().await?;
                sleep(Duration::from_millis(400)).await;
                l
            }
        };
        let memory = format!("dumpsys meminfo -s {}", app.pid);
        let (now, memory) = tokio::join!(sample(), self.shell(&memory));
        let now = now?;
        *self.cpu.lock().unwrap() = Some((app.pid, now.0, now.1));
        // 100 nhịp mỗi giây, nên số nhịp chia số giây chính là phần trăm của một nhân.
        let cpu = if now.1 > at { ((now.0 - ticks) / (now.1 - at) * 10.0).round() / 10.0 } else { 0.0 };
        let kb: f64 = number(find(r"TOTAL PSS:\s+(\d+)", &memory?).as_deref()).unwrap_or(0.0);
        Ok(json!({"bundleId": app.package, "cpu": cpu.max(0.0), "memoryMB": (kb / 1024.0).round() as u64}))
    }
    pub async fn apps(&self) -> Result<Vec<Value>> {
        let out = self.shell("pm list packages -3").await?;
        let mut all: Vec<&str> = out.lines().filter_map(|l| l.trim().strip_prefix("package:")).collect();
        all.sort();
        Ok(all.into_iter().map(|p| json!({"bundleId": p, "name": p})).collect())
    }
    pub async fn launch(&self, package: &str) -> Result<()> {
        if !Regex::new(r"^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)+$").unwrap().is_match(package) {
            return Err(Error::bad("Bundle ID không hợp lệ"));
        }
        let script = format!(
            "C=$(cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.LAUNCHER {package} | tail -1); \
             case \"$C\" in */*) am force-stop {package}; am start --activity-clear-task -n \"$C\" 2>&1;; *) echo Error: none;; esac"
        );
        opened(&self.shell(&script).await?, "Không mở được app")
    }
    pub async fn open_url(&self, url: &str) -> Result<()> {
        opened(&self.shell(&format!("am start -a android.intent.action.VIEW -d {} 2>&1", quote(url))).await?, "Không có app nào mở được liên kết này")
    }

    // ── Quay, log, crash ────────────────────────────────────────────
    pub async fn record(&self) -> Result<Child> {
        let api: u32 = number(Some(&self.shell("getprop ro.build.version.sdk").await?)).unwrap_or(0);
        // Trước Android 14, `screenrecord` tự dừng sau 3 phút.
        let limit = if api >= 34 { 0 } else { 180 };
        let serial = self.find_serial().await.ok_or_else(|| Error::command("Máy ảo Android chưa bật"))?;
        let script = format!("screenrecord --time-limit {limit} --bit-rate 8000000 {VIDEO}");
        Ok(command(&sdk().unwrap().adb).args(["-s", &serial, "shell", &script]).spawn()?)
    }
    pub async fn stop_recording(&self, r: &mut Recording) -> Result<()> {
        self.shell(STOP_VIDEO).await?;
        let _ = timeout(Duration::from_secs(20), r.child.wait()).await;
        self.adb().await?.args(["pull", VIDEO]).arg(&r.file).limit(60).output().await?;
        self.shell(&format!("rm -f {VIDEO}")).await.map(drop)
    }
    /// `logcat` của riêng app. Lọc theo uid thì vẫn đúng khi app khởi động lại.
    pub async fn follow_log(&self, app: &Front) -> Result<Child> {
        let serial = self.find_serial().await.ok_or_else(|| Error::command("Máy ảo Android chưa bật"))?;
        let script = format!("logcat -v year -T 1 {}", self.filter(app).await?);
        Ok(command(&sdk().unwrap().adb).args(["-s", &serial, "shell", &script]).stdout(Stdio::piped()).spawn()?)
    }
    async fn filter(&self, app: &Front) -> Result<String> {
        let api: u32 = number(Some(&self.shell("getprop ro.build.version.sdk").await?)).unwrap_or(0);
        Ok(if api >= 31 { format!("--uid={}", app.uid) } else { format!("--pid={}", app.pid) })
    }
    pub async fn recent_log(&self, app: &Front) -> Vec<Value> {
        let Ok(filter) = self.filter(app).await else { return vec![] };
        let out = self.shell(&format!("logcat -d -v year {filter} -t $(($(date +%s)-120)).000")).await.unwrap_or_default();
        out.lines().filter_map(log_line).collect()
    }
    /// Crash trong 15 phút gần nhất của app.
    pub async fn crash(&self, app: &Front) -> Option<String> {
        let out = self.shell("logcat -b crash -d -v year -t $(($(date +%s)-900)).000").await.ok()?;
        out.contains(&app.package).then_some(out)
    }
    pub async fn version(&self, app: &Front) -> Option<String> {
        let out = self.shell(&format!("dumpsys package {} 2>/dev/null | grep -m2 -E 'versionName|versionCode'", app.package)).await.ok()?;
        let (name, code) = (find(r"versionName=(\S+)", &out)?, find(r"versionCode=(\d+)", &out)?);
        Some(format!("{name} ({code})"))
    }
    pub async fn describe(&self) -> String {
        let release = self.shell("getprop ro.build.version.release").await.unwrap_or_default();
        format!("{}, Android {}", self.name.replace('_', " "), release.trim())
    }
}

/// Gỡ cổng chuyển tiếp ngay khi đã nối xong, hoặc khi app ngắt giữa chừng. Kết nối đang mở không bị ảnh hưởng.
struct Forward {
    serial: String,
    port: u16,
}
impl Drop for Forward {
    fn drop(&mut self) {
        let remove = command(&sdk().unwrap().adb).args(["-s", &self.serial, "forward", "--remove", &format!("tcp:{}", self.port)]).kill_on_drop(false).spawn();
        drop(remove);
    }
}

const STOP_VIDEO: &str = "for p in $(pidof screenrecord); do grep -q remote-simulator /proc/$p/cmdline && kill -INT $p; done";

fn opened(out: &str, message: &str) -> Result<()> {
    if out.contains("Error") { Err(Error::command(message)) } else { Ok(()) }
}

async fn server_file() -> Result<PathBuf> {
    static ONCE: AsyncMutex<()> = AsyncMutex::const_new(());
    let _one = ONCE.lock().await;
    let file = data().join(format!("scrcpy-server-v{VERSION}"));
    if !file.exists() {
        std::fs::create_dir_all(data())?;
        let part = file.with_extension("part");
        let url = format!("https://github.com/Genymobile/scrcpy/releases/download/v{VERSION}/scrcpy-server-v{VERSION}");
        run("curl").args(["-fsSL", "--retry", "3", "-o"]).arg(&part).arg(url).limit(90).output().await.map_err(|_| Error::command("Không tải được scrcpy-server, kiểm tra mạng của máy Mac"))?;
        if hex(Sha256::digest(std::fs::read(&part)?)) != SHA256 {
            return Err(Error::command("Tệp scrcpy-server tải về không khớp mã băm"));
        }
        std::fs::rename(part, &file)?;
    }
    Ok(file)
}

// ── Kênh điều khiển ─────────────────────────────────────────────────
pub struct Hand {
    out: mpsc::UnboundedSender<Vec<u8>>,
    waiting: Mutex<HashMap<i64, oneshot::Sender<()>>>,
    next: AtomicI64,
    closed: AtomicBool,
    quit: Notify,
}
impl Hand {
    fn start(child: Child, socket: TcpStream) -> Arc<Self> {
        let (mut rx, mut tx) = socket.into_split();
        let (out, mut outbox) = mpsc::unbounded_channel::<Vec<u8>>();
        let me = Arc::new(Self { out, waiting: Mutex::default(), next: AtomicI64::new(1), closed: AtomicBool::new(false), quit: Notify::new() });
        let hand = me.clone();
        tokio::spawn(async move {
            let _child = child; // tắt cùng lúc với kênh này
            let write = async {
                while let Some(m) = outbox.recv().await {
                    if tx.write_all(&m).await.is_err() {
                        break;
                    }
                }
            };
            let read = async {
                loop {
                    match rx.read_u8().await? {
                        0 => {
                            let n = rx.read_u32().await? as u64;
                            tokio::io::copy(&mut (&mut rx).take(n), &mut tokio::io::sink()).await?;
                        }
                        1 => {
                            let id = rx.read_i64().await?;
                            if let Some(w) = hand.waiting.lock().unwrap().remove(&id) {
                                let _ = w.send(());
                            }
                        }
                        _ => return std::io::Result::Ok(()),
                    }
                }
            };
            tokio::select! { _ = write => {}, _ = read => {}, _ = hand.quit.notified() => {} }
            hand.closed.store(true, Ordering::Relaxed);
            hand.waiting.lock().unwrap().clear();
        });
        me
    }
    fn send(&self, m: Vec<u8>) -> Result<()> {
        self.out.send(m).map_err(|_| Error::command("Kết nối tới máy ảo bị ngắt"))
    }
    async fn clipboard(&self, text: &str, paste: bool) -> Result<()> {
        let (id, (tx, rx)) = (self.next.fetch_add(1, Ordering::Relaxed), oneshot::channel());
        self.waiting.lock().unwrap().insert(id, tx);
        let mut m = vec![9];
        m.extend(id.to_be_bytes());
        m.push(paste as u8);
        m.extend((text.len() as u32).to_be_bytes());
        m.extend(text.bytes());
        self.send(m)?;
        match timeout(Duration::from_secs(8), rx).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(Error::command("Không gửi được chữ")),
        }
    }
}

fn touch(action: u8, finger: i64, x: f64, y: f64, s: &Screen) -> Vec<u8> {
    let at = |v: f64, size: u32| ((v.clamp(0.0, 1.0) * size as f64) as u32).min(size.saturating_sub(1)).to_be_bytes();
    let mut m = vec![2, action];
    m.extend(finger.to_be_bytes());
    m.extend(at(x, s.width));
    m.extend(at(y, s.height));
    m.extend((s.width as u16).to_be_bytes());
    m.extend((s.height as u16).to_be_bytes());
    m.extend(if action == 1 { 0u16 } else { u16::MAX }.to_be_bytes());
    m.extend([0; 8]); // không có nút chuột
    m
}
fn press(code: i32, meta: i32) -> Vec<u8> {
    let (code, meta) = (code.to_be_bytes(), meta.to_be_bytes());
    [0, 1].into_iter().flat_map(|action| [&[0, action][..], &code, &[0; 4], &meta].concat()).collect()
}
/// Mã phím HID sang mã phím Android.
fn key(usage: u64) -> Option<i32> {
    Some(match usage {
        0x04..=0x1D => 29 + (usage - 4) as i32,
        0x28 => 66,
        0x29 => 111,
        0x2A => 67,
        0x2B => 61,
        0x2C => 62,
        0x4F => 22,
        0x50 => 21,
        0x51 => 20,
        0x52 => 19,
        _ => return None,
    })
}
fn meta(held: &BTreeSet<&'static str>) -> i32 {
    held.iter().map(|k| match *k { "shift" => 0x41, "control" => 0x3000, "option" => 0x12, _ => 0x30000 }).sum()
}

// ── H.264: Annex B sang dạng có độ dài đứng trước ───────────────────
fn nals(b: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= b.len() {
        // Byte thứ ba lớn hơn 1 thì chắc chắn không có dấu bắt đầu nào phủ lên nó.
        match b[i + 2] {
            2.. => i += 3,
            1 if b[i] == 0 && b[i + 1] == 0 => {
                starts.push(i);
                i += 3;
            }
            _ => i += 1,
        }
    }
    let end = |k: usize| starts.get(k + 1).copied().unwrap_or(b.len());
    let trim = |mut s: &'_ [u8]| -> usize {
        while let [rest @ .., 0] = s {
            s = rest;
        }
        s.len()
    };
    starts.iter().enumerate().map(|(k, s)| &b[s + 3..end(k)]).map(|n| &n[..trim(n)]).filter(|n| !n.is_empty()).collect()
}
fn lengths(frame: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(frame.len() + 16);
    for n in nals(frame) {
        out.extend((n.len() as u32).to_be_bytes());
        out.extend(n);
    }
    out
}
/// SPS và PPS đóng gói theo avcC.
fn parameters(config: &[u8]) -> Option<Vec<u8>> {
    let all = nals(config);
    let pick = |kind: u8| all.iter().filter(move |n| n[0] & 0x1F == kind).copied().collect::<Vec<_>>();
    let (sps, pps) = (pick(7), pick(8));
    let first = sps.first().filter(|s| s.len() >= 4 && !pps.is_empty())?;
    let mut out = vec![1, first[1], first[2], first[3], 0xFF, 0xE0 | sps.len() as u8];
    let add = |out: &mut Vec<u8>, sets: &[&[u8]]| {
        for s in sets {
            out.extend((s.len() as u16).to_be_bytes());
            out.extend(*s);
        }
    };
    add(&mut out, &sps);
    out.push(pps.len() as u8);
    add(&mut out, &pps);
    Some(out)
}

// ── Đọc kết quả lệnh ────────────────────────────────────────────────
fn parse_screen(out: &str) -> Option<Screen> {
    let size = |k: &str| {
        let c = Regex::new(&format!(r"\b{k}=(\d+)x(\d+)")).unwrap().captures(out)?;
        Some((c[1].parse::<u32>().ok()?, c[2].parse::<u32>().ok()?))
    };
    let ((width, height), (w, h)) = (size("cur")?, size("init")?);
    // Dòng "Override density" nếu có thì đứng sau "Physical density".
    let density: f64 = Regex::new(r"density: (\d+)").unwrap().captures_iter(out).last()?[1].parse().ok()?;
    (width > 0 && height > 0 && density > 0.0).then_some(Screen { width, height, scale: density / 160.0, wide: w > h })
}
/// (nhịp CPU đã dùng, giây từ lúc bật máy) từ `/proc/<pid>/stat` và `/proc/uptime`.
fn parse_cpu(out: &str) -> Option<(f64, f64)> {
    let (stat, uptime) = out.trim().rsplit_once('\n')?;
    let f: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect(); // tên tiến trình có thể chứa dấu cách
    let ticks = number::<f64>(f.get(11).copied())? + number::<f64>(f.get(12).copied())?;
    Some((ticks, number(uptime.split_whitespace().next())?))
}
pub fn log_line(line: &str) -> Option<Value> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"^\d{4}-\d\d-\d\d (\d\d:\d\d:\d\d\.\d{3})\s+\d+\s+\d+ ([VDIWEF]) (.*?)\s*: (.*)$").unwrap());
    let c = r.captures(line.trim_end())?;
    let level = match &c[2] { "V" | "D" => "Debug", "I" => "Info", "W" => "Warning", "E" => "Error", _ => "Fault" };
    let message: String = c[4].chars().take(4000).collect();
    Some(json!({"t": &c[1], "l": level, "s": &c[3], "m": message}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_packets() {
        let config = [0, 0, 0, 1, 0x67, 0x42, 0xC0, 0x2A, 9, 0, 0, 0, 1, 0x68, 0xCE, 1];
        assert_eq!(parameters(&config), Some(vec![1, 0x42, 0xC0, 0x2A, 0xFF, 0xE1, 0, 5, 0x67, 0x42, 0xC0, 0x2A, 9, 1, 0, 3, 0x68, 0xCE, 1]));
        assert_eq!(lengths(&[0, 0, 0, 1, 0x65, 0, 0, 3, 1, 0, 0, 1, 0x65, 7]), [0, 0, 0, 5, 0x65, 0, 0, 3, 1, 0, 0, 0, 2, 0x65, 7]);
        for bad in [&[][..], &[0], &[0, 0, 1], &[0, 0, 0, 1, 0x67, 1], &[1, 2, 3, 4]] {
            assert_eq!(parameters(bad), None);
        }
    }
    #[test]
    fn control_packets() {
        let s = Screen { width: 1080, height: 2400, scale: 2.625, wide: false };
        let m = touch(0, 1, 0.5, 1.0, &s);
        assert_eq!((m.len(), &m[..2], &m[10..18], &m[22..24]), (32, &[2, 0][..], &[0, 0, 2, 28, 0, 0, 9, 95][..], &[255, 255][..]));
        assert_eq!(press(4, 0).len(), 28);
        assert_eq!((key(0x04), key(0x1D), key(0x2A), key(0x1E)), (Some(29), Some(54), Some(67), None));
    }
    #[test]
    fn command_output() {
        let out = "    init=1080x2400 420dpi mMin=220 cur=2400x1080 app=2400x1080\nPhysical density: 420\nOverride density: 480\n";
        assert!(parse_screen(out) == Some(Screen { width: 2400, height: 1080, scale: 3.0, wide: false }));
        assert!(parse_screen("").is_none());
        let cpu = "1384 (n (x) s) S 436 436 0 0 -1 4194624 25617 0 614 0 215 281 0 0 10 -10\n247.17 689.10\n";
        assert_eq!(parse_cpu(cpu), Some((496.0, 247.17)));
        assert_eq!(
            log_line("2026-12-26 10:27:05.718   632  2012 E My Tag : a: b"),
            Some(json!({"t": "10:27:05.718", "l": "Error", "s": "My Tag", "m": "a: b"}))
        );
        assert_eq!(log_line("--------- beginning of system"), None);
        assert_eq!(quote("a'b"), r"'a'\''b'");
        assert_eq!((avd_name("avd-Pixel_10"), avd_name("avd-../x"), avd_name("avd-"), avd_name("x")), (Some("Pixel_10"), None, None, None));
        assert_eq!((release(37), release(30), release(26)), ("17".into(), "11".into(), "API 26".into()));
    }
}
