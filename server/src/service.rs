//! Chạy nền bằng launchd (macOS) hoặc systemd của người dùng (Linux): đóng Terminal vẫn chạy, lỗi thì tự chạy lại.
use std::{
    fs,
    net::{Ipv4Addr, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use plist::{Dictionary, Value};
use serde_json::Value as Json;
use sha2::{Digest, Sha256};

use crate::{LINUX, Options, mcp, say, setup, t};

type Any<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Có trong môi trường khi server do launchd hoặc systemd chạy.
pub const BACKGROUND: &str = "REMOTE_SIM_BACKGROUND";

struct Service {
    label: String,
    config: PathBuf,
}
impl Service {
    fn new(opt: &Options) -> Any<Self> {
        let config = std::path::absolute(opt.config())?;
        // Mỗi thư mục cấu hình là một server riêng.
        let base = if LINUX { "remote-simulator" } else { "com.remotesim.server" };
        let label = match &opt.config_dir {
            None => base.into(),
            Some(_) => format!("{base}.{}", &setup::hex(Sha256::digest(config.to_string_lossy().as_bytes()))[..8]),
        };
        Ok(Self { label, config })
    }
    fn domain() -> String {
        format!("gui/{}", unsafe { libc::getuid() })
    }
    fn launchctl(args: &[&str]) -> std::io::Result<std::process::Output> {
        Command::new("/bin/launchctl").args(args).stdin(Stdio::null()).output()
    }
    fn systemctl(args: &[&str]) -> std::io::Result<std::process::Output> {
        Command::new("systemctl").arg("--user").args(args).stdin(Stdio::null()).output()
    }
    fn unit(&self) -> String {
        format!("{}.service", self.label)
    }
    fn target(&self) -> String {
        format!("{}/{}", Self::domain(), self.label)
    }
    fn loaded(&self) -> bool {
        if LINUX {
            let state = Self::systemctl(&["show", "-p", "ActiveState", "--value", &self.unit()]).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
            return state.is_ok_and(|s| !matches!(s.as_str(), "" | "inactive" | "failed"));
        }
        Self::launchctl(&["print", &self.target()]).is_ok_and(|o| o.status.success())
    }
    /// macOS tự chạy mọi tệp trong LaunchAgents khi đăng nhập, nên chỉ đặt vào đó khi được yêu cầu.
    fn at_login(&self) -> PathBuf {
        let home = std::env::home_dir().unwrap_or_default();
        if LINUX {
            return std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from).join("systemd/user").join(self.unit());
        }
        home.join("Library/LaunchAgents").join(format!("{}.plist", self.label))
    }
    fn this_session(&self) -> PathBuf {
        if LINUX {
            // Thư mục này tự mất khi đăng xuất hẳn hoặc tắt máy.
            let run = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(|| format!("/run/user/{}", unsafe { libc::getuid() }).into(), PathBuf::from);
            return run.join("systemd/user").join(self.unit());
        }
        self.config.join("launchd.plist")
    }
    fn log(&self) -> PathBuf {
        let folder = if LINUX { ".local/state/remote-simulator" } else { "Library/Logs" };
        std::env::home_dir().unwrap_or_default().join(folder).join(format!("{}.log", self.label))
    }
    /// Ghi tệp dịch vụ rồi chạy.
    fn load(&self, opt: &Options, login: bool) -> Any<()> {
        let file = if login { self.at_login() } else { self.this_session() };
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        let exe = std::env::current_exe()?;
        let steps: Vec<(&str, std::process::Output)> = if LINUX {
            fs::write(&file, unit(self, opt, &exe)?)?;
            let missing = |_| t("Background mode needs systemd.", "Chế độ chạy nền cần systemd.");
            let mut steps = vec![("systemctl", Self::systemctl(&["daemon-reload"]).map_err(missing)?)];
            if login {
                steps.push(("systemctl", Self::systemctl(&["enable", &self.unit()])?));
            }
            steps.push(("systemctl", Self::systemctl(&["start", &self.unit()])?));
            steps
        } else {
            job(self, opt, &exe)?.to_file_xml(&file)?;
            vec![("launchctl", Self::launchctl(&["bootstrap", &Self::domain(), &file.to_string_lossy()])?)]
        };
        if let Some((name, out)) = steps.iter().find(|(_, o)| !o.status.success()) {
            let why = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            self.unload()?;
            return Err(format!("{name}: {why}").into());
        }
        Ok(())
    }
    fn unload(&self) -> Any<()> {
        if LINUX && self.at_login().exists() {
            Self::systemctl(&["disable", &self.unit()])?;
        }
        if self.loaded() {
            if LINUX {
                Self::systemctl(&["stop", &self.unit()])?;
            } else {
                Self::launchctl(&["bootout", &self.target()])?;
            }
            let start = Instant::now();
            while self.loaded() {
                if start.elapsed() > Duration::from_secs(20) {
                    return Err(t("The background server did not stop.", "Server chạy nền không chịu dừng.").into());
                }
                sleep(Duration::from_millis(200));
            }
        }
        for p in [self.at_login(), self.this_session()] {
            if p.exists() {
                fs::remove_file(p)?;
            }
        }
        if LINUX {
            let _ = Self::systemctl(&["daemon-reload"]);
        }
        Ok(())
    }
    fn link(&self) -> Option<Link> {
        Link::read(&fs::read_to_string(self.config.join("pairing-link")).ok()?)
    }
}

/// Những gì đọc lại được từ liên kết ghép nối mà server ghi ra khi đã sẵn sàng.
struct Link {
    text: String,
    lan: Vec<String>,
    remote: Option<String>,
}
impl Link {
    fn read(text: &str) -> Option<Self> {
        let d: Json = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(text.trim().rsplit_once("d=")?.1).ok()?).ok()?;
        Some(Self {
            text: text.trim().into(),
            lan: d["l"].as_array()?.iter().filter_map(|l| Some(l.as_str()?.to_owned())).collect(),
            remote: d["p"].as_str().map(Into::into),
        })
    }
    fn answers(&self) -> bool {
        let port = self.lan.first().and_then(|l| l.rsplit(':').next()?.parse().ok());
        port.is_some_and(|p: u16| TcpStream::connect((Ipv4Addr::LOCALHOST, p)).is_ok())
    }
}

fn strings(all: impl IntoIterator<Item = String>) -> Value {
    Value::Array(all.into_iter().map(Value::String).collect())
}
type Invocation = (Vec<String>, Vec<(&'static str, String)>);
/// Lệnh và môi trường để chạy lại đúng server này.
fn invocation(s: &Service, opt: &Options, exe: &Path) -> Any<Invocation> {
    let path = |p: &Path| std::path::absolute(p).map(|p| p.to_string_lossy().into_owned());
    let mut args = vec![path(exe)?, "--port".into(), opt.port.to_string(), format!("--mailbox={}", opt.mailbox), "--max-bitrate".into(), opt.max_bitrate.to_string()];
    args.extend(["--reports-dir".into(), path(&opt.reports_dir)?, "--config-dir".into(), path(&s.config)?]);
    if opt.no_tunnel {
        args.push("--no-tunnel".into());
    }
    if opt.no_menubar {
        args.push("--no-menubar".into());
    }
    if let Some(o) = &opt.public_origin {
        args.extend(["--public-origin".into(), o.clone()]);
    }
    for d in &opt.device {
        args.extend(["--device".into(), d.clone()]);
    }
    // Dịch vụ chỉ được cho PATH tối thiểu, không thấy cloudflared của Homebrew hay ~/.local/bin.
    let mut env = vec![(BACKGROUND, "1".to_owned())];
    let mac = ["DEVELOPER_DIR"].as_slice();
    let linux = ["LANG", "LC_ALL", "DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY"].as_slice(); // máy ảo Android dùng card đồ hoạ qua màn hình
    for k in ["PATH", "ANDROID_HOME", "ANDROID_SDK_ROOT", "ANDROID_AVD_HOME", "JAVA_HOME", "REMOTE_SIM_LAUNCHER"].iter().chain(if LINUX { linux } else { mac }) {
        if let Ok(v) = std::env::var(k) {
            env.push((k, v));
        }
    }
    Ok((args, env))
}
/// Trong tệp của systemd, % và $ có nghĩa riêng.
fn unit_word(s: &str, command: bool) -> String {
    let s = s.replace('\\', r"\\").replace('"', "\\\"").replace('%', "%%");
    format!("\"{}\"", if command { s.replace('$', "$$") } else { s })
}
fn unit(s: &Service, opt: &Options, exe: &Path) -> Any<String> {
    let (args, env) = invocation(s, opt, exe)?;
    let run = args.iter().map(|a| unit_word(a, true)).collect::<Vec<_>>().join(" ");
    let env: String = env.iter().map(|(k, v)| format!("Environment={}\n", unit_word(&format!("{k}={v}"), false))).collect();
    let log = s.log().to_string_lossy().replace('%', "%%");
    Ok(format!(
        "[Unit]\nDescription=Remote Simulator server\nStartLimitIntervalSec=0\n\n[Service]\nExecStart={run}\n{env}Restart=on-failure\nRestartSec=2\nTimeoutStopSec=15\nStandardOutput=append:{log}\nStandardError=append:{log}\n\n[Install]\nWantedBy=default.target\n"
    ))
}
fn job(s: &Service, opt: &Options, exe: &Path) -> Any<Value> {
    let (args, vars) = invocation(s, opt, exe)?;
    let env: Dictionary = vars.into_iter().map(|(k, v)| (k.to_owned(), Value::String(v))).collect();
    let mut keep = Dictionary::new();
    keep.insert("SuccessfulExit".into(), false.into());
    let log = s.log().to_string_lossy().into_owned();
    let mut d = Dictionary::new();
    d.insert("Label".into(), s.label.clone().into());
    d.insert("ProgramArguments".into(), strings(args));
    d.insert("EnvironmentVariables".into(), env.into());
    d.insert("RunAtLoad".into(), true.into());
    d.insert("KeepAlive".into(), keep.into());
    d.insert("ProcessType".into(), "Interactive".into()); // đừng làm chậm việc truyền hình
    d.insert("ExitTimeOut".into(), 15.into());
    d.insert("StandardOutPath".into(), log.clone().into());
    d.insert("StandardErrorPath".into(), log.into());
    Ok(d.into())
}

pub async fn start(opt: &Options, login: bool) -> Any<()> {
    let s = Service::new(opt)?;
    setup::install_baguette().await?; // tải ở đây để thấy tiến độ
    s.unload()?;
    // Chờ cổng được trả lại; còn bận thì là một server khác.
    let start = Instant::now();
    while TcpStream::connect((Ipv4Addr::LOCALHOST, opt.port)).is_ok() {
        if start.elapsed() > Duration::from_secs(3) {
            return Err(crate::port_in_use().into());
        }
        sleep(Duration::from_millis(200));
    }
    setup::identity(&s.config, opt.reset_token)?; // chỉ đổi token một lần, không phải mỗi lần launchd chạy lại
    let _ = fs::remove_file(s.config.join("pairing-link"));
    // Mỗi lần tự tay chạy là bắt đầu chỉ trong mạng này, trừ khi yêu cầu khác.
    setup::set_remote(&s.config, opt.tunnel)?;
    if let Some(dir) = s.log().parent() {
        fs::create_dir_all(dir)?;
    }
    setup::write_private(&s.log(), "")?;
    s.load(opt, login)?;
    if opt.tunnel {
        say!("Starting. Opening the remote connection takes about 15 seconds...", "Đang khởi động, mở kết nối từ xa mất khoảng 15 giây...");
    }
    let start = Instant::now();
    let link = loop {
        if let Some(l) = s.link().filter(Link::answers) {
            break l;
        }
        // Bật kèm máy ảo có thể mất vài phút.
        if start.elapsed() > Duration::from_secs(if opt.device.is_empty() { 60 } else { 300 }) {
            let log = fs::read_to_string(s.log()).unwrap_or_default();
            let rows: Vec<&str> = log.lines().collect();
            s.unload()?;
            return Err(format!("{}\n{}", t("The server did not start. End of its log:", "Server không khởi động được. Cuối log:"), rows[rows.len().saturating_sub(10)..].join("\n")).into());
        }
        sleep(Duration::from_millis(300));
    };
    setup::print_qr(&link.text)?;
    show(&s, &link);
    #[cfg(target_os = "macos")]
    if let Err(e) = add_app(opt, login, true) {
        eprintln!("Remote Simulator.app: {e}");
    }
    if login {
        say!("It also starts when you log in to this computer.", "Server cũng tự chạy khi bạn đăng nhập máy tính.");
    } else {
        say!("It runs until you log out or restart. To start it at login too: {} start --login", "Server chạy tới khi bạn đăng xuất hoặc khởi động lại máy. Muốn tự chạy khi đăng nhập: {} start --login", mcp::shell_word(&mcp::launcher()));
    }
    if LINUX {
        say!("On a computer you only reach over SSH, run this once so it keeps running after you log out: loginctl enable-linger", "Nếu chỉ vào máy này qua SSH, chạy lệnh này một lần để server không tắt khi bạn thoát: loginctl enable-linger");
    }
    Ok(())
}
fn show(s: &Service, l: &Link) {
    let (lan, remote, log, cmd) = (l.lan.join("  "), l.remote.clone().unwrap_or_else(|| format!("{}  ({} remote on)", t("off", "đang tắt"), mcp::shell_word(&mcp::launcher()))), s.log(), mcp::shell_word(&mcp::launcher()));
    let log = log.display();
    say!(
        "\nThe server is running in the background; you can close this window.\n  Wi-Fi:   {lan}\n  Remote:  {remote}\n  Log:     {log}\n  Stop:    {cmd} stop\n  QR code: {cmd} qr\nThe code gives full control of the simulators, so do not share it.",
        "\nServer đang chạy nền, có thể đóng cửa sổ này.\n  Wi-Fi:   {lan}\n  Từ xa:   {remote}\n  Log:     {log}\n  Dừng:    {cmd} stop\n  Mã QR:   {cmd} qr\nMã này cho toàn quyền điều khiển máy ảo, đừng chia sẻ."
    );
}
/// Thêm hoặc cập nhật Remote Simulator.app. Server dùng thư mục cấu hình riêng thì không có app.
#[cfg(target_os = "macos")]
pub fn add_app(opt: &Options, login: bool, replace: bool) -> Any<()> {
    if opt.config_dir.is_some() && std::env::var_os("REMOTE_SIM_APP_DIR").is_none() {
        return Ok(());
    }
    let (mut args, mut vars) = invocation(&Service::new(opt)?, opt, &std::env::current_exe()?)?;
    if opt.config_dir.is_none() && let Some(i) = args.iter().position(|a| a == "--config-dir") {
        args.drain(i..i + 2); // có tham số này là thành một dịch vụ tên khác
    }
    if login {
        args.push("--login".into());
    }
    if opt.tunnel {
        args.push("--tunnel".into());
    }
    vars.retain(|(k, _)| *k != BACKGROUND);
    let app = crate::bundle::install(&args, &vars, replace)?;
    say!("You can also start it from the app list: {}", "Cũng mở được từ danh sách ứng dụng: {}", app.display());
    Ok(())
}
#[cfg(target_os = "macos")]
pub async fn open(opt: &Options, login: bool) -> Any<()> {
    let s = Service::new(opt)?;
    fs::create_dir_all(&s.config)?;
    if !opt.no_menubar {
        fs::write(s.config.join(crate::menubar::POP_UP), "")?;
    }
    if !s.loaded() && let Err(e) = start(opt, login).await {
        let _ = fs::remove_file(s.config.join(crate::menubar::POP_UP));
        if let Some(m) = objc2::MainThreadMarker::new() {
            crate::menubar::alert(m, &e.to_string());
        }
        return Err(e);
    }
    if opt.no_menubar && let Some(m) = objc2::MainThreadMarker::new() {
        crate::menubar::alert(m, t("The server is running in the background.", "Server đang chạy nền."));
    }
    Ok(())
}
pub fn stop(opt: &Options) -> Any<()> {
    let s = Service::new(opt)?;
    if s.loaded() || s.at_login().exists() {
        s.unload()?;
        say!("Stopped. It will not start at login.", "Đã dừng, và không tự chạy khi đăng nhập nữa.");
    } else {
        say!("The server is not running in the background.", "Server không chạy nền.");
    }
    Ok(())
}
pub fn remote(opt: &Options, on: bool) -> Any<()> {
    let s = Service::new(opt)?;
    s.link().filter(Link::answers).ok_or(t("The server is not running.", "Server không chạy."))?;
    setup::set_remote(&s.config, on)?;
    if on {
        say!("Opening the remote connection, about 15 seconds...", "Đang mở kết nối từ xa, khoảng 15 giây...");
    }
    let start = Instant::now();
    loop {
        sleep(Duration::from_millis(500));
        let address = s.link().and_then(|l| l.remote);
        match address {
            Some(a) if on => say!("Remote access is on: {}", "Đã bật kết nối từ xa: {}", a),
            None if !on => say!("Remote access is off. Only the local network works now.", "Đã tắt kết nối từ xa. Giờ chỉ dùng được trong cùng mạng."),
            _ if on && !setup::remote_switch(&s.config).exists() => return Err(t("Remote access is not available. Install cloudflared first (on a Mac: brew install cloudflared), and check that the server was not started with --no-tunnel.", "Chưa bật được kết nối từ xa. Hãy cài cloudflared trước (trên Mac: brew install cloudflared).").into()),
            _ if start.elapsed() > Duration::from_secs(45) => return Err(t("No answer from the server yet. Check its log.", "Server chưa phản hồi. Xem log của server.").into()),
            _ => continue,
        }
        return Ok(());
    }
}
pub fn status(opt: &Options) -> Any<()> {
    let s = Service::new(opt)?;
    match (s.loaded(), s.link().filter(Link::answers)) {
        (true, Some(l)) => {
            show(&s, &l);
            if s.at_login().exists() {
                say!("It also starts when you log in to this computer.", "Server cũng tự chạy khi bạn đăng nhập máy tính.");
            }
        }
        (true, None) => say!("The background server is still starting or keeps failing. Log: {}", "Server chạy nền đang khởi động hoặc bị lỗi liên tục. Log: {}", s.log().display()),
        (false, Some(_)) => say!("The server is running in a Terminal window, not in the background.", "Server đang chạy trong một cửa sổ Terminal, không phải chạy nền."),
        (false, None) => say!("The server is not running.", "Server không chạy."),
    }
    Ok(())
}
pub fn qr(opt: &Options) -> Any<()> {
    let link = Service::new(opt)?.link().filter(Link::answers).ok_or(t("The server is not running.", "Server không chạy."))?;
    setup::print_qr(&link.text)?;
    say!("\nThis code gives full control of the simulators, so do not share it.", "\nMã này cho toàn quyền điều khiển máy ảo, đừng chia sẻ.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn job_keeps_options() {
        let opt = Options::parse_from(["rs", "start", "--port", "7500", "--no-tunnel", "--mailbox", "", "--device", "avd-A B", "--config-dir", "/c", "--reset-token"]);
        let s = Service::new(&opt).unwrap();
        assert_eq!(s.label.rsplit('.').next().unwrap().len(), 8);
        let j = job(&s, &opt, Path::new("/bin/rs")).unwrap();
        let args: Vec<_> = j.as_dictionary().unwrap()["ProgramArguments"].as_array().unwrap().iter().map(|a| a.as_string().unwrap().to_owned()).collect();
        // Launchd chạy đúng các tham số này, nên phải đọc lại được y như cũ.
        let again = Options::parse_from(&args);
        assert_eq!((again.port, again.no_tunnel, again.mailbox.as_str(), &again.device, again.reset_token), (7500, true, "", &vec!["avd-A B".to_owned()], false));
        assert!(again.task.is_none());
    }
    #[test]
    fn systemd_unit_is_quoted() {
        let opt = Options::parse_from(["rs", "start", "--config-dir", "/c", "--reports-dir", "/a b/50% $x\"y"]);
        let text = unit(&Service::new(&opt).unwrap(), &opt, Path::new("/bin/rs")).unwrap();
        assert!(text.contains(r#"ExecStart="/bin/rs" "--port" "7443""#));
        assert!(text.contains(r#""--reports-dir" "/a b/50%% $$x\"y""#), "{text}");
        assert!(text.contains("Environment=\"REMOTE_SIM_BACKGROUND=1\"\n"));
    }
    #[test]
    fn reads_both_links() {
        let d = URL_SAFE_NO_PAD.encode(r#"{"l":["https://a.local:7443"],"p":null}"#);
        for l in [format!("remotesim://pair?d={d}"), format!("{}#d={d}\n", setup::PAIR_PAGE)] {
            assert_eq!(Link::read(&l).unwrap().lan, ["https://a.local:7443"]);
        }
        assert!(Link::read("").is_none());
    }
}
