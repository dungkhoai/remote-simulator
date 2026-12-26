//! Server cho app Remote Simulator. Chạy trên máy có máy ảo: Mac (iOS và Android) hoặc Linux (chỉ Android).
//!
//!   iPhone (Wi-Fi) --TLS, ghim chứng chỉ--> server --> baguette, simctl
//!   iPhone (4G/5G) --Cloudflare tunnel----> server --> baguette, simctl
mod android;
mod api;
#[cfg(target_os = "macos")]
mod bundle;
mod device;
mod live;
mod mcp;
#[cfg(target_os = "macos")]
mod menubar;
mod proc;
mod service;
mod setup;
mod update;

use std::{
    collections::HashMap,
    net::{SocketAddr, TcpListener},
    path::PathBuf,
    process::ExitCode,
    sync::{Arc, Mutex, OnceLock, atomic::AtomicUsize},
    time::Duration,
};

use axum::{
    Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{get, post},
};
use axum_server::{Handle, tls_rustls::RustlsConfig};
use clap::{Parser, Subcommand};
use sha2::{Digest, Sha256};
use tokio::{
    signal::unix::{SignalKind, signal},
    sync::watch,
    time::timeout,
};

use android::Phone;
use device::Device;
use proc::{Error, Result};

pub const LINUX: bool = cfg!(target_os = "linux");

/// Chọn câu theo ngôn ngữ của máy tính: tiếng Việt nếu máy dùng tiếng Việt, còn lại là tiếng Anh.
pub fn t(en: &'static str, vi: &'static str) -> &'static str {
    static VI: OnceLock<bool> = OnceLock::new();
    let vietnamese = *VI.get_or_init(|| {
        if LINUX {
            let set = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()));
            return set.is_some_and(|l| l.starts_with("vi"));
        }
        let out = std::process::Command::new("defaults").args(["read", "-g", "AppleLanguages"]).output();
        out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).lines().nth(1).is_some_and(|l| l.trim().trim_matches('"').starts_with("vi")))
    });
    if vietnamese { vi } else { en }
}
#[macro_export]
macro_rules! say {
    ($en:literal, $vi:literal $(, $a:expr)*) => {
        if $crate::t("", "vi").is_empty() { println!($en $(, $a)*) } else { println!($vi $(, $a)*) }
    };
}

/// Control and test apps in the Android Emulator, and on a Mac also the iOS Simulator, from your phone.
#[derive(Parser)]
#[command(version)]
pub struct Options {
    #[command(subcommand)]
    task: Option<Task>,
    /// Port for the local network. The next port up is used by the tunnel, on this computer only
    #[arg(long, global = true, default_value_t = 7443, value_parser = clap::value_parser!(u16).range(1..65535))]
    port: u16,
    /// Also allow connections from outside the local network, through a free Cloudflare Tunnel
    #[arg(long, global = true, conflicts_with_all = ["no_tunnel", "public_origin"])]
    tunnel: bool,
    /// Local network only, and never allow turning on remote access
    #[arg(long, global = true)]
    no_tunnel: bool,
    /// Address of your own tunnel, pointing to port + 1
    #[arg(long, global = true)]
    public_origin: Option<String>,
    /// ntfy server where the phone looks up the new address; leave empty to turn it off
    #[arg(long, global = true, default_value = "https://ntfy.sh")]
    mailbox: String,
    /// Video limit in Mbps
    #[arg(long, global = true, default_value_t = 8.0)]
    pub max_bitrate: f64,
    /// Where the token and certificate are kept [default: ~/.config/remote-simulator]
    #[arg(long, global = true)]
    config_dir: Option<PathBuf>,
    /// Where bug reports are saved
    #[arg(long, global = true, env = "REMOTE_SIM_REPORTS", default_value_os_t = std::env::home_dir().unwrap_or_default().join("remote-simulator/bug-reports"))]
    pub reports_dir: PathBuf,
    /// Change the token; every phone has to pair again
    #[arg(long, global = true)]
    reset_token: bool,
    /// Boot this simulator at startup: a UDID, or avd-NAME for Android (can be repeated)
    #[arg(long, global = true, value_name = "ID")]
    device: Vec<String>,
    /// Do not show the menu bar icon while running in the background
    #[arg(long, global = true, hide = LINUX)]
    no_menubar: bool,
}
#[derive(Clone, Copy, PartialEq, clap::ValueEnum)]
pub enum Switch {
    On,
    Off,
}
#[derive(Subcommand)]
enum Task {
    /// Let an agent read bug reports over MCP (stdio)
    Mcp {
        /// Folder with the bug reports, if it is not the default one
        reports: Option<PathBuf>,
        /// Add this MCP server to Claude Code and print the setup for other agents
        #[arg(long)]
        install: bool,
    },
    /// Run the server in the background, so you can close Terminal. Run again to restart it or change its options
    Start {
        /// Also start it every time you log in to this computer
        #[arg(long)]
        login: bool,
    },
    /// Stop the background server, and no longer start it at login
    Stop,
    /// Show whether the server is running, and its addresses
    Status,
    /// Show the pairing QR code of the running server again
    Qr,
    /// Turn remote access on or off while the server is running
    Remote {
        #[arg(value_enum)]
        state: Switch,
    },
    /// Update to the latest version, and restart the background server if it is running
    Update,
    /// Icon trên thanh menu, do server chạy nền tự mở
    #[cfg(target_os = "macos")]
    #[command(hide = true)]
    Menubar,
    /// Do Remote Simulator.app gọi: chạy server nếu chưa chạy, rồi mở menu của icon
    #[cfg(target_os = "macos")]
    #[command(hide = true)]
    Open {
        #[arg(long)]
        login: bool,
    },
    /// Thêm Remote Simulator.app vào danh sách ứng dụng, tệp cài đặt gọi
    #[cfg(target_os = "macos")]
    #[command(hide = true)]
    App,
}
impl Options {
    /// Địa chỉ riêng thì luôn mở, không có gì để bật tắt.
    pub fn can_remote(&self) -> bool {
        !self.no_tunnel && self.public_origin.is_none()
    }
    pub fn config(&self) -> PathBuf {
        self.config_dir.clone().unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".config/remote-simulator"))
    }
}
pub fn port_in_use() -> &'static str {
    t(
        "The port is in use. If another server is running, stop it first: press Ctrl+C in its window, or run remote-simulator stop.",
        "Cổng đang bận. Nếu có server khác đang chạy thì tắt nó trước: bấm Ctrl+C ở cửa sổ của nó, hoặc chạy remote-simulator stop.",
    )
}

#[derive(Clone)]
pub enum Machine {
    Ios(Arc<Device>),
    Android(Arc<Phone>),
}
impl Machine {
    async fn close(&self) {
        match self {
            Machine::Ios(d) => d.close().await,
            Machine::Android(p) => p.close().await,
        }
    }
}

pub struct App {
    pub opt: Options,
    pub name: String,
    pub public: Mutex<Option<String>>,
    pub mailbox: Option<String>,
    pub token_hash: [u8; 32],
    /// Số lần muốn mở kết nối từ xa mà máy chưa cài cloudflared.
    pub no_cloudflared: AtomicUsize,
    devices: Mutex<HashMap<String, Machine>>,
}
impl App {
    pub fn device(&self, id: &str) -> Result<Machine> {
        let mut all = self.devices.lock().unwrap();
        if let Some(m) = all.get(id) {
            return Ok(m.clone());
        }
        let made = if let Some(name) = android::avd_name(id) {
            Machine::Android(Arc::new(Phone::new(name)?))
        } else if api::is_udid(id) && LINUX {
            return Err(Error::http(axum::http::StatusCode::NOT_FOUND, "Không có simulator này"));
        } else if api::is_udid(id) {
            Machine::Ios(Arc::new(Device::new(id.to_uppercase())))
        } else {
            return Err(Error::bad("Thiếu hoặc sai mã simulator"));
        };
        all.insert(id.into(), made.clone());
        Ok(made)
    }
}

fn routes(app: Arc<App>) -> Router {
    Router::new()
        .route("/rs/info", get(api::info))
        .route("/rs/stats", get(api::stats))
        .route("/rs/apps", get(api::apps))
        .route("/rs/logs", get(live::logs))
        .route("/rs/launch", post(api::launch))
        .route("/rs/bug", post(api::bug))
        .route("/rs/bugs", get(api::bugs))
        .route("/rs/bugs/{id}", get(api::bug_item))
        .route("/rs/bugs/{id}/status", post(api::bug_status))
        .route("/rs/bugs/{id}/edit", post(api::bug_edit))
        .route("/rs/bugs/{id}/delete", post(api::bug_delete))
        .route("/rs/bugs/{id}/{file}", get(api::bug_image))
        .route("/rs/repair", post(api::repair))
        .route("/rs/keyboard", get(api::keyboard).post(api::set_keyboard))
        .route("/rs/type", post(api::type_text))
        .route("/grid/api", get(api::grid))
        .route("/grid/api/start", post(api::start))
        .route("/grid/api/shutdown", post(api::shutdown))
        .route("/mcp", post(api::mcp_http))
        .route("/pasteboard", post(api::pasteboard))
        .route("/openurl", post(api::open_url))
        .route("/helper/{udid}/stream.avcc", get(live::video))
        .route("/helper/{udid}/ws", get(live::control))
        .route("/helper/{udid}/screenshot", get(api::screenshot))
        .route("/helper/{udid}/recording/start", post(api::record_start))
        .route("/helper/{udid}/recording/stop", post(api::record_stop))
        .fallback(api::missing)
        .layer(DefaultBodyLimit::max(48 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(app.clone(), api::guard))
        .with_state(app)
}

#[tokio::main]
async fn main() -> ExitCode {
    let opt = Options::parse();
    setup::adopt_old_folders(&std::env::home_dir().unwrap_or_default());
    let outcome = match &opt.task {
        Some(Task::Mcp { reports, install: true }) => mcp::install(reports.as_deref()),
        Some(Task::Mcp { reports, .. }) => mcp::stdio(reports.as_ref().unwrap_or(&opt.reports_dir)).map_err(Into::into),
        Some(Task::Start { login }) => service::start(&opt, *login).await,
        Some(Task::Stop) => service::stop(&opt),
        Some(Task::Status) => service::status(&opt),
        Some(Task::Qr) => service::qr(&opt),
        Some(Task::Remote { state }) => service::remote(&opt, *state == Switch::On),
        Some(Task::Update) => update::run(),
        #[cfg(target_os = "macos")]
        Some(Task::Menubar) => menubar::run(&opt),
        #[cfg(target_os = "macos")]
        Some(Task::Open { login }) => service::open(&opt, *login).await,
        #[cfg(target_os = "macos")]
        Some(Task::App) => service::add_app(&opt, false, false),
        None => serve(opt).await,
    };
    if let Err(e) = outcome {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

async fn serve(opt: Options) -> std::result::Result<(), Box<dyn std::error::Error + Send + Sync>> {
    setup::install_baguette().await?;
    let config = opt.config();
    let background = std::env::var_os(service::BACKGROUND).is_some();
    let me = Arc::new(setup::identity(&config, opt.reset_token)?);
    let (port, inner) = (opt.port, opt.port + 1);
    // Giữ cả hai cổng trước khi làm gì khác. Cổng thứ hai chỉ dành cho tunnel trên chính máy này.
    let bind = |ip: [u8; 4], port| TcpListener::bind(SocketAddr::from((ip, port))).and_then(|l| l.set_nonblocking(true).map(|_| l));
    let (Ok(outer), Ok(local)) = (bind([0; 4], port), bind([127, 0, 0, 1], inner)) else {
        return Err(port_in_use().into());
    };

    let mailbox = opt.mailbox.trim_end_matches('/').to_owned();
    // Địa chỉ riêng thì cố định, không cần hộp thư.
    let mailbox = Some(mailbox).filter(|m| m.starts_with("https://") && !opt.no_tunnel && opt.public_origin.is_none());
    let app = Arc::new(App {
        name: setup::computer_name().await?,
        public: Mutex::new(opt.public_origin.clone()),
        mailbox,
        token_hash: Sha256::digest(&me.token).into(),
        no_cloudflared: AtomicUsize::new(0),
        devices: Mutex::default(),
        opt,
    });
    let can_remote = app.opt.can_remote();
    let handle = Handle::new();
    let tls = RustlsConfig::from_config(Arc::new(me.tls.clone()));
    tokio::spawn(axum_server::from_tcp_rustls(outer, tls)?.handle(handle.clone()).serve(routes(app.clone()).into_make_service()));
    tokio::spawn(axum_server::from_tcp(local)?.handle(handle.clone()).serve(routes(app.clone()).into_make_service()));
    let _awake = setup::stay_awake(background);
    if LINUX && !android::has_sdk() {
        say!("The Android SDK was not found, so no emulators will be listed. Install Android Studio, or set ANDROID_HOME.", "Không thấy Android SDK nên danh sách máy ảo sẽ trống. Hãy cài Android Studio, hoặc đặt ANDROID_HOME.");
    }

    let (quit, quitting) = watch::channel(false);
    let mut link_task = None;
    // Icon hiện ngay từ đầu, để người dùng thấy server đang khởi động.
    #[cfg(target_os = "macos")]
    let ready = Arc::new(OnceLock::<(String, Vec<String>)>::new());
    #[cfg(target_os = "macos")]
    if background && !app.opt.no_menubar {
        let (a, me, ready) = (app.clone(), me.clone(), ready.clone());
        tokio::spawn(menubar::show(app.clone(), quit.subscribe(), move || ready.get().map(|(first, lan)| (first.clone(), setup::pairing_link(&a, &me, lan)))));
    }
    if can_remote {
        if !background {
            setup::set_remote(&config, app.opt.tunnel)?;
        }
        link_task = Some(tokio::spawn(setup::remote(app.clone(), inner, config.clone(), quitting)));
        if let Some(m) = app.mailbox.clone() {
            tokio::spawn(setup::announce(app.clone(), m, me.token.clone()));
        }
        let switch = setup::remote_switch(&config);
        if switch.exists() {
            say!("Opening the remote connection, about 15 seconds...", "Đang mở kết nối từ xa, khoảng 15 giây...");
            let start = std::time::Instant::now();
            while switch.exists() && app.public.lock().unwrap().is_none() && start.elapsed() < Duration::from_secs(30) {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
    for udid in &app.opt.device {
        let booted = match app.device(udid) { Ok(m) => api::boot(&m).await, Err(e) => Err(e) };
        if let Err(e) = booted {
            say!("Could not boot {udid}: {e}", "Không bật được {udid}: {e}");
        }
    }

    let lan = setup::lan(&app.name, port).await;
    let link = setup::pairing_link(&app, &me, &lan);
    let link_file = config.join("pairing-link");
    setup::write_private(&link_file, &link)?;
    // Địa chỉ từ xa đổi giữa chừng thì lệnh qr và status cũng phải thấy.
    tokio::spawn({
        let (app, me, lan, mut last) = (app.clone(), me.clone(), lan.clone(), link.clone());
        async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let now = setup::pairing_link(&app, &me, &lan);
                if now != last && setup::write_private(&link_file, &now).is_ok() {
                    last = now;
                }
            }
        }
    });
    if background {
        // Đầu ra đi vào tệp log, không để mã ghép nối ở đó.
        say!("Ready.", "Sẵn sàng.");
    } else {
        setup::print_qr(&link)?;
    }
    #[cfg(target_os = "macos")]
    let _ = ready.set((lan.first().cloned().unwrap_or_default(), lan.clone()));
    let (lan, remote, reports) = (lan.join("  "), app.public.lock().unwrap().clone().unwrap_or(t("off (turn on with --tunnel)", "đang tắt (bật bằng --tunnel)").into()), app.opt.reports_dir.display());
    if !background { say!(
        "\nOpen Remote Simulator on your phone and scan the code above.\n  Wi-Fi:   {lan}\n  Remote:  {remote}\n  Bugs:    {reports}\nThis code gives full control of the simulators, so do not share it. Press Ctrl+C to stop.\nTo keep it running after you close Terminal: press Ctrl+C, then run {} start",
        "\nMở app Remote Simulator trên điện thoại và quét mã trên.\n  Wi-Fi:     {lan}\n  Từ xa:     {remote}\n  Báo bug:   {reports}\nMã này cho toàn quyền điều khiển máy ảo, đừng chia sẻ. Ctrl+C để dừng.\nMuốn đóng Terminal mà server vẫn chạy: Ctrl+C rồi chạy {} start",
        mcp::shell_word(&mcp::launcher())
    ); }

    // Chỉ trỏ tới tệp token, không in token ra màn hình.
    let (token, setup) = (mcp::shell_word(&std::path::absolute(config.join("token"))?.to_string_lossy()), mcp::shell_word(&mcp::launcher()));
    let connect = format!("claude mcp add --transport http simulator-bugs http://127.0.0.1:{inner}/mcp --header \"Authorization: Bearer $(cat {token})\"");
    say!(
        "\nLet an agent read the bugs (MCP), one of:\n  {setup} mcp --install      (works even when this server is off)\n  {connect}",
        "\nCho agent đọc bug (MCP), chọn một:\n  {setup} mcp --install      (dùng được cả khi server tắt)\n  {connect}"
    );

    let (mut int, mut term, mut hup) = (signal(SignalKind::interrupt())?, signal(SignalKind::terminate())?, signal(SignalKind::hangup())?);
    tokio::select! { _ = int.recv() => {}, _ = term.recv() => {}, _ = hup.recv() => {} }

    let _ = quit.send(true);
    handle.graceful_shutdown(Some(Duration::from_secs(1)));
    let all: Vec<_> = app.devices.lock().unwrap().values().cloned().collect();
    for d in all {
        d.close().await;
    }
    if let Some(task) = link_task {
        let _ = timeout(Duration::from_secs(4), task).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await; // chờ các tiến trình con nhận tín hiệu dừng
    Ok(())
}
