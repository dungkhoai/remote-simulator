//! Khởi động: Baguette, token, chứng chỉ, tunnel, hộp thư địa chỉ, mã QR.
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, OnceLock, atomic::Ordering},
    time::{Duration, Instant, SystemTime},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use regex::Regex;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    sync::watch,
    time::sleep,
};

use crate::{
    App, LINUX,
    proc::{command, run, stop},
    say,
};

type Any<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const VERSION: &str = "0.6.2";
const SHA256: &str = "50739580c162bfd69b58ca3d6b6075aaf2a8df1f355241b87ce9eafd1b730329";

/// Trước 0.3 tên là ios-remote-simulator. Đổi tên các thư mục cũ để không mất ghép nối và báo cáo bug.
pub fn adopt_old_folders(home: &Path) {
    for place in ["", ".config", "Library/Application Support"] {
        let (old, new) = (home.join(place).join("ios-remote-simulator"), home.join(place).join("remote-simulator"));
        // Thư mục nhà có thể chứa bản mã nguồn cùng tên, chỉ đụng tới thư mục do server tạo.
        let ours = !place.is_empty() || (old.join("bug-reports").is_dir() && !old.join(".git").exists());
        if ours && old.is_dir() && !new.exists() {
            let _ = std::fs::rename(&old, &new);
        }
    }
}

pub fn data() -> PathBuf {
    std::env::home_dir().unwrap_or_default().join(if LINUX { ".local/share/remote-simulator" } else { "Library/Application Support/remote-simulator" })
}
pub fn baguette() -> &'static Path {
    static P: OnceLock<PathBuf> = OnceLock::new();
    P.get_or_init(|| data().join(format!("baguette-v{VERSION}-macOS-arm64/Baguette")))
}
pub fn hex(b: impl AsRef<[u8]>) -> String {
    b.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Tải đúng bản đã ghim và kiểm tra mã băm trước khi giải nén.
pub async fn install_baguette() -> Any<()> {
    // Baguette chỉ dùng cho máy ảo iOS.
    if LINUX || baguette().exists() {
        return Ok(());
    }
    say!("Downloading Baguette {VERSION} (46 MB, first run only)...", "Tải Baguette {VERSION} (46 MB, chỉ lần đầu)...");
    fs::create_dir_all(data())?;
    let tmp = tempfile::tempdir_in(data())?;
    let archive = tmp.path().join("b.tgz");
    let url = format!("https://github.com/tddworks/baguette/releases/download/v{VERSION}/baguette_v{VERSION}_macOS_arm64.tar.gz");
    if !Command::new("curl").args(["-fL", "--progress-bar", "--retry", "3", "-o"]).arg(&archive).arg(url).status().await?.success() {
        return Err(crate::t("Could not download Baguette. Check your connection and try again.", "Không tải được Baguette, kiểm tra mạng rồi chạy lại.").into());
    }
    if hex(Sha256::digest(fs::read(&archive)?)) != SHA256 {
        return Err(crate::t("The Baguette download does not match its pinned hash. Stopping.", "Tệp Baguette tải về không khớp mã băm, dừng lại.").into());
    }
    run("tar").arg("-xzf").arg(&archive).arg("-C").arg(tmp.path()).output().await.map_err(|e| e.message)?;
    let folder = baguette().parent().unwrap();
    fs::rename(tmp.path().join(folder.file_name().unwrap()), folder)?;
    Ok(())
}

pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    f.set_permissions(fs::Permissions::from_mode(0o600))?;
    f.write_all(text.as_bytes())
}

#[allow(deprecated)] // iPhone không cần thuật toán hậu lượng tử ở đây, còn thư viện thay thế phải biên dịch thêm mã C
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}
pub struct Identity {
    pub token: String,
    pub fingerprint: String,
    pub tls: rustls::ServerConfig,
}
pub fn identity(dir: &Path, reset: bool) -> Any<Identity> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let (token, cert, key) = (dir.join("token"), dir.join("cert.pem"), dir.join("key.pem"));
    if reset || !token.exists() {
        let mut b = [0; 32];
        getrandom::fill(&mut b).map_err(|e| e.to_string())?;
        write_private(&token, &URL_SAFE_NO_PAD.encode(b))?;
    }
    if !cert.exists() || !key.exists() {
        let pair = rcgen::KeyPair::generate()?;
        let mut params = rcgen::CertificateParams::new(vec!["remote-simulator.local".into()])?;
        params.distinguished_name.push(rcgen::DnType::CommonName, "Remote Simulator");
        write_private(&key, &pair.serialize_pem())?;
        fs::write(&cert, params.self_signed(&pair)?.pem())?;
    }
    fs::set_permissions(&key, fs::Permissions::from_mode(0o600))?;
    let der = CertificateDer::from_pem_file(&cert)?;
    let fingerprint = hex(Sha256::digest(&der));
    let mut tls = rustls::ServerConfig::builder_with_provider(provider()).with_safe_default_protocol_versions()?.with_no_client_auth().with_single_cert(vec![der], PrivateKeyDer::from_pem_file(&key)?)?;
    tls.alpn_protocols = vec![b"http/1.1".to_vec()]; // WebSocket của app đi qua HTTP/1.1
    Ok(Identity { token: fs::read_to_string(&token)?.trim().to_owned(), fingerprint, tls })
}

// ── Địa chỉ từ xa ───────────────────────────────────────────────────
fn sign(token: &str, s: &str) -> String {
    let mut m = Hmac::<Sha256>::new_from_slice(token.as_bytes()).unwrap();
    m.update(s.as_bytes());
    hex(m.finalize().into_bytes())
}
/// Hộp thư là một topic ntfy có tên suy ra từ token nên người ngoài không đoán được.
/// Thư có chữ ký: app sẽ gửi token tới địa chỉ trong thư, nên phải chắc thư do đúng máy Mac này viết.
fn letter(token: &str, url: &str, now: u64) -> (String, String) {
    let body = URL_SAFE_NO_PAD.encode(json!({"u": url, "t": now}).to_string());
    let signature = sign(token, &format!("address.{body}"));
    (format!("rs-{}", &sign(token, "topic")[..40]), format!("{body}.{signature}"))
}

pub async fn announce(app: Arc<App>, base: String, token: String) {
    let (mut sent, mut warned) = (None::<(String, Instant)>, false);
    loop {
        let url = app.public.lock().unwrap().clone();
        // ntfy giữ thư 12 giờ nên gửi lại mỗi 6 giờ, kể cả khi địa chỉ không đổi.
        let fresh = |u: &String| sent.as_ref().is_some_and(|(s, at)| s == u && at.elapsed() < Duration::from_secs(6 * 3600));
        if let Some(url) = url.filter(|u| !fresh(u)) {
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
            let (topic, letter) = letter(&token, &url, now);
            let post = run("curl").args(["-fsS", "-m", "15", "-H", "Firebase: no", "--data-binary", "@-", &format!("{base}/{topic}")]);
            match post.input(letter.into_bytes()).limit(20).output().await {
                Ok(_) => (sent, warned) = (Some((url, Instant::now())), false),
                Err(e) => {
                    if !warned {
                        say!("Could not post the new address to the mailbox, will retry: {e}", "Chưa gửi được địa chỉ mới lên hộp thư, sẽ thử lại: {e}");
                    }
                    warned = true;
                    sleep(Duration::from_secs(25)).await;
                }
            }
        }
        sleep(Duration::from_secs(5)).await;
    }
}

/// Cloudflare báo địa chỉ sớm hơn DNS vài giây. Điện thoại hỏi quá sớm thì câu trả lời "không có" bị nhớ lại một lúc,
/// nên chờ tới khi có bản ghi. Hỏi thẳng 1.1.1.1 để không làm bẩn bộ nhớ DNS của mạng này.
async fn wait_for_dns(url: &str) {
    let host = url.trim_start_matches("https://");
    let over_https = format!("https://1.1.1.1/dns-query?name={host}&type=A");
    for _ in 0..8 {
        // Linux thường không có sẵn dig.
        let found = if LINUX {
            let answer = run("curl").args(["-fsS", "-m", "4", "-H", "accept: application/dns-json", &over_https]).lenient().limit(5).text().await;
            answer.is_ok_and(|a| a.contains("\"Answer\""))
        } else {
            let answer = run("dig").args(["+short", "+time=2", "+tries=1", "@1.1.1.1", host]).lenient().limit(4).text().await;
            answer.is_ok_and(|ip| ip.lines().any(|l| l.parse::<std::net::Ipv4Addr>().is_ok()))
        };
        if found {
            return sleep(Duration::from_secs(5)).await; // DNS của các nhà mạng thấy bản ghi chậm hơn một chút
        }
        sleep(Duration::from_secs(2)).await;
    }
}

/// Có tệp này trong thư mục cấu hình thì server mở kết nối từ xa, xoá đi thì đóng. Icon, lệnh `remote` và `--tunnel` đều dùng nó,
/// nên server tự chạy lại sau lỗi vẫn giữ đúng lựa chọn.
pub fn remote_switch(config: &Path) -> std::path::PathBuf {
    config.join("remote-on")
}
pub fn set_remote(config: &Path, on: bool) -> std::io::Result<()> {
    let f = remote_switch(config);
    if on {
        return write_private(&f, "");
    }
    fs::remove_file(f).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}
/// Mở và đóng tunnel theo công tắc ở trên, tới khi server dừng.
pub async fn remote(app: Arc<App>, port: u16, config: std::path::PathBuf, mut quit: watch::Receiver<bool>) {
    let switch = remote_switch(&config);
    loop {
        while !switch.exists() {
            tokio::select! { _ = sleep(Duration::from_millis(500)) => {}, _ = quit.changed() => return }
        }
        let (off, closing) = watch::channel(false);
        let mut open = tokio::spawn(tunnel(app.clone(), port, closing));
        let done = loop {
            tokio::select! {
                _ = sleep(Duration::from_millis(500)) => if !switch.exists() { break false },
                _ = quit.changed() => break true,
                // Chỉ tự kết thúc khi thiếu cloudflared.
                _ = &mut open => { let _ = set_remote(&config, false); break false }
            }
        };
        let _ = off.send(true);
        if !open.is_finished() {
            let _ = open.await;
        }
        if done {
            return;
        }
    }
}
async fn tunnel(app: Arc<App>, port: u16, mut quit: watch::Receiver<bool>) {
    let address = Regex::new(r"https://[a-z0-9-]+\.trycloudflare\.com").unwrap();
    loop {
        let Ok(mut child) = command("cloudflared").args(["tunnel", "--no-autoupdate", "--url", &format!("http://127.0.0.1:{port}")]).stderr(Stdio::piped()).spawn() else {
            let how = if LINUX { "https://github.com/cloudflare/cloudflared/releases" } else { "brew install cloudflared" };
            say!("cloudflared is not installed, so only the local network will work. To install it: {how}", "Chưa có cloudflared nên chỉ dùng được trong cùng mạng. Cài bằng: {how}");
            app.no_cloudflared.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let mut lines = BufReader::new(child.stderr.take().unwrap()).lines();
        let read = async {
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(m) = address.find_iter(&line).find(|m| !m.as_str().starts_with("https://api.")) {
                    wait_for_dns(m.as_str()).await;
                    *app.public.lock().unwrap() = Some(m.as_str().to_owned());
                }
            }
        };
        let done = tokio::select! { _ = read => false, _ = quit.changed() => true };
        *app.public.lock().unwrap() = None;
        stop(&mut child, libc::SIGTERM, 3).await;
        if done {
            return;
        }
        say!("The tunnel closed, retrying in 5 seconds...", "Tunnel bị ngắt, thử lại sau 5 giây...");
        tokio::select! { _ = sleep(Duration::from_secs(5)) => {}, _ = quit.changed() => return }
    }
}

// ── Mã QR ───────────────────────────────────────────────────────────
pub async fn computer_name() -> Any<String> {
    let name = if LINUX { fs::read_to_string("/proc/sys/kernel/hostname")? } else { run("scutil").args(["--get", "LocalHostName"]).text().await.map_err(|e| e.message)? };
    Ok(name.trim().split('.').next().unwrap_or_default().to_owned())
}
/// Máy không tự ngủ khi server đang chạy. Chạy nền thì không làm cạn pin: Mac chỉ giữ thức lúc cắm điện, laptop Linux thì không giữ.
pub fn stay_awake(background: bool) -> Option<tokio::process::Child> {
    let pid = std::process::id().to_string();
    if !LINUX {
        return command("caffeinate").args([if background { "-s" } else { "-i" }, "-w", &pid]).spawn().ok();
    }
    let battery = fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().any(|f| f.file_name().to_string_lossy().starts_with("BAT"));
    if background && battery {
        return None;
    }
    let hold = ["--what=idle", "--who=remote-simulator", "--why=The server is running", "tail", "-f", "/dev/null", "--pid", &pid];
    command("systemd-inhibit").args(hold).spawn().ok()
}
pub async fn lan(name: &str, port: u16) -> Vec<String> {
    let out = if LINUX {
        // Bỏ các mạng ảo của Docker và máy ảo, điện thoại không tới được.
        let all = run("ip").args(["-4", "-o", "addr", "show"]).text().await.unwrap_or_default();
        let real = |l: &&str| !["docker", "br-", "virbr", "veth"].iter().any(|v| l.split_whitespace().nth(1).is_some_and(|n| n.starts_with(v)));
        all.lines().filter(real).collect::<Vec<_>>().join("\n")
    } else {
        run("ifconfig").text().await.unwrap_or_default()
    };
    let ip = Regex::new(r"inet (\d+\.\d+\.\d+\.\d+)").unwrap();
    let ips = ip.captures_iter(&out).map(|c| c[1].to_owned()).filter(|i| !i.starts_with("127.") && !i.starts_with("169.254.")).take(2);
    std::iter::once(format!("{name}.local")).chain(ips).map(|h| format!("https://{h}:{port}")).collect()
}
/// Trang mở app, để quét bằng camera hay app QR nào cũng được. Phần sau dấu # không bao giờ được gửi lên mạng.
pub const PAIR_PAGE: &str = "https://dungkhoai.github.io/remote-simulator/pair/";
pub fn pairing_link(app: &App, me: &Identity, lan: &[String]) -> String {
    let d = json!({"n": app.name, "t": me.token, "f": me.fingerprint, "l": lan, "p": *app.public.lock().unwrap(), "m": app.mailbox});
    format!("{PAIR_PAGE}#d={}", URL_SAFE_NO_PAD.encode(d.to_string()))
}
/// Vẽ bằng chữ đen trên nền trắng cố định, để quét được dù Terminal nền sáng hay tối.
pub fn print_qr(link: &str) -> Any<()> {
    let code = qrcode::QrCode::with_error_correction_level(link, qrcode::EcLevel::L)?;
    let art = code.render::<qrcode::render::unicode::Dense1x2>().dark_color(qrcode::render::unicode::Dense1x2::Dark).light_color(qrcode::render::unicode::Dense1x2::Light).build();
    for line in art.lines() {
        println!("\x1b[38;5;16;48;5;231m{line}\x1b[0m");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_folders_move_once() {
        let home = std::env::temp_dir().join(format!("rs-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let make = |p: &str| { std::fs::create_dir_all(home.join(p).parent().unwrap()).unwrap(); std::fs::write(home.join(p), p).unwrap() };
        make(".config/ios-remote-simulator/token");
        make("ios-remote-simulator/bug-reports/a/report.md");
        make("Library/Application Support/ios-remote-simulator/x");
        make("Library/Application Support/remote-simulator/y"); // đã có thư mục mới thì giữ nguyên cả hai
        adopt_old_folders(&home);
        for p in [".config/remote-simulator/token", "remote-simulator/bug-reports/a/report.md", "Library/Application Support/ios-remote-simulator/x"] {
            assert!(home.join(p).exists(), "{p}");
        }
        assert!(!home.join(".config/ios-remote-simulator").exists());
        make("ios-remote-simulator/server/main.rs"); // mã nguồn tải về, không phải của server
        std::fs::remove_dir_all(home.join("remote-simulator")).unwrap();
        adopt_old_folders(&home);
        assert!(home.join("ios-remote-simulator/server/main.rs").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// Chữ ký mẫu lấy từ bản server cũ; app kiểm theo đúng cách này nên không được đổi.
    #[test]
    fn letter_format() {
        let (topic, letter) = letter("secret", "https://a.trycloudflare.com", 1798248078);
        assert_eq!(topic, "rs-3449a20acaa334a8706f89ed6f8597e296f9f1fb");
        let (body, signature) = letter.split_once('.').unwrap();
        assert_eq!(signature, sign("secret", &format!("address.{body}")));
        let old = "eyJ1IjogImh0dHBzOi8vYS50cnljbG91ZGZsYXJlLmNvbSIsICJ0IjogMTc5ODI0ODA3OH0";
        assert_eq!(sign("secret", &format!("address.{old}")), "ad41eb76e4a0cc73719f2c5ab2c87f911bb1226856e25671432f618788fa37a3");
    }
    #[test]
    fn identity_is_kept_and_private() {
        let dir = tempfile::tempdir().unwrap();
        let a = identity(dir.path(), false).unwrap();
        let b = identity(dir.path(), false).unwrap();
        assert_eq!((&a.token, &a.fingerprint), (&b.token, &b.fingerprint));
        assert_ne!(identity(dir.path(), true).unwrap().token, a.token);
        for f in ["token", "key.pem"] {
            assert_eq!(fs::metadata(dir.path().join(f)).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }
}
