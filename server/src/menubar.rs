//! Icon trên thanh menu của Mac khi server chạy nền. Là một tiến trình riêng để lỗi giao diện không làm hỏng server;
//! server gửi trạng thái qua stdin, stdin đóng (server dừng) thì icon tự mất.
use std::{
    cell::{Cell, RefCell},
    fs::{self, File},
    io::BufRead,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Arc, Mutex, atomic::Ordering},
    time::Duration,
};

use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::AnyObject, sel};
use objc2_app_kit::{
    NSAlert, NSApplication, NSApplicationActivationPolicy, NSImage, NSImageView, NSMenu, NSMenuItem, NSPasteboard, NSPasteboardTypeString, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength,
};
use objc2_foundation::{NSData, NSObject, NSObjectProtocol, NSPoint, NSRect, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString, NSTimer};
use serde::{Deserialize, Serialize};
use tokio::{io::AsyncWriteExt, sync::watch};

use crate::{App, Options, live, setup, t};

/// Cạnh của mã QR trong menu, tính bằng point.
const QR_SIDE: u32 = 260;

/// Có tệp này trong thư mục cấu hình thì icon tự mở menu.
pub const POP_UP: &str = "open-menu";

type Any<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
struct State {
    lan: String,
    remote: Option<String>,
    /// Số điện thoại đang mở một máy ảo. `lan` và `link` trống khi server còn đang khởi động.
    phones: usize,
    link: String,
    /// Công tắc kết nối từ xa; None khi server không cho bật.
    switch: Option<bool>,
    no_cloudflared: usize,
}

// MARK: Phía server

/// Mở icon và báo cho nó mỗi khi có gì thay đổi.
pub async fn show(app: Arc<App>, mut quit: watch::Receiver<bool>, ready: impl Fn() -> Option<(String, String)> + Send + 'static) {
    let switch = setup::remote_switch(&app.opt.config());
    let Ok(exe) = std::env::current_exe() else { return };
    let mut cmd = tokio::process::Command::new(exe);
    cmd.arg("menubar").arg("--reports-dir").arg(&app.opt.reports_dir).arg("--config-dir").arg(app.opt.config());
    let Ok(mut child) = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).kill_on_drop(true).spawn() else { return };
    let Some(mut pipe) = child.stdin.take() else { return };
    let mut sent = None;
    loop {
        let remote = app.public.lock().unwrap().clone(); // nhả khoá trước khi gọi ready(), hàm đó cũng cần khoá này
        let (lan, link) = ready().unwrap_or_default();
        let now = State { lan, remote, phones: live::DRIVERS.load(Ordering::Relaxed), link, switch: app.opt.can_remote().then(|| switch.exists()), no_cloudflared: app.no_cloudflared.load(Ordering::Relaxed) };
        if sent.as_ref() != Some(&now) {
            let line = serde_json::to_string(&now).unwrap_or_default() + "\n";
            if pipe.write_all(line.as_bytes()).await.is_err() {
                return;
            }
            sent = Some(now);
        }
        tokio::select! { _ = tokio::time::sleep(Duration::from_secs(1)) => {}, _ = quit.changed() => return }
    }
}

// MARK: Phía icon

#[derive(Default)]
struct Shared {
    state: Option<State>,
    /// Kết quả của lệnh cập nhật, chờ hiện cho người dùng.
    notice: Option<String>,
}

struct Ivars {
    shared: Arc<Mutex<Shared>>,
    shown: RefCell<Option<State>>,
    updating: Cell<bool>,
    reports: PathBuf,
    config: PathBuf,
    label: String,
    icon: Retained<NSStatusItem>,
    head: Retained<NSMenuItem>,
    lan: Retained<NSMenuItem>,
    remote: Retained<NSMenuItem>,
    switch: Retained<NSMenuItem>,
    update: Retained<NSMenuItem>,
    qr: Retained<NSMenuItem>,
    code: Retained<NSImageView>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Bar;

    unsafe impl NSObjectProtocol for Bar {}

    impl Bar {
        #[unsafe(method(tick:))]
        fn tick(&self, _: Option<&AnyObject>) {
            self.refresh();
        }
        #[unsafe(method(popUp:))]
        fn pop_up(&self, _: Option<&AnyObject>) {
            if let Some(b) = self.ivars().icon.button(self.mtm()) { unsafe { b.performClick(None) } }
        }
        #[unsafe(method(copyLan:))]
        fn copy_lan(&self, _: Option<&AnyObject>) {
            if let Some(s) = &*self.ivars().shown.borrow() { copy(&s.lan) }
        }
        #[unsafe(method(copyRemote:))]
        fn copy_remote(&self, _: Option<&AnyObject>) {
            if let Some(a) = self.ivars().shown.borrow().as_ref().and_then(|s| s.remote.as_ref()) { copy(a) }
        }
        #[unsafe(method(toggleRemote:))]
        fn toggle_remote(&self, _: Option<&AnyObject>) {
            let on = self.ivars().shown.borrow().as_ref().is_some_and(|s| s.switch == Some(true));
            let _ = setup::set_remote(&self.ivars().config, !on);
        }
        #[unsafe(method(openBugs:))]
        fn open_bugs(&self, _: Option<&AnyObject>) {
            let _ = fs::create_dir_all(&self.ivars().reports);
            let _ = Command::new("/usr/bin/open").arg(&self.ivars().reports).spawn();
        }
        #[unsafe(method(update:))]
        fn update(&self, _: Option<&AnyObject>) {
            self.start_update();
        }
        #[unsafe(method(restart:))]
        fn restart(&self, _: Option<&AnyObject>) {
            let job = format!("gui/{}/{}", unsafe { libc::getuid() }, self.ivars().label);
            let _ = apart(Command::new("/bin/launchctl").args(["kickstart", "-k", &job])).spawn();
        }
        #[unsafe(method(stop:))]
        fn stop(&self, _: Option<&AnyObject>) {
            let Ok(exe) = std::env::current_exe() else { return };
            let mut c = Command::new(exe);
            c.arg("stop");
            // Tên dịch vụ có đuôi khi server dùng thư mục cấu hình riêng.
            if self.ivars().label != "com.remotesim.server" { c.arg("--config-dir").arg(&self.ivars().config); }
            let _ = apart(&mut c).spawn();
        }
    }
);

/// Tách khỏi nhóm tiến trình của server, vì launchd dừng cả nhóm đó khi server dừng hay chạy lại.
fn apart(c: &mut Command) -> &mut Command {
    c.process_group(0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}
pub fn alert(mtm: MainThreadMarker, text: &str) {
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str("Remote Simulator"));
    alert.setInformativeText(&NSString::from_str(text));
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    alert.runModal();
}
fn copy(s: &str) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    board.setString_forType(&NSString::from_str(s), unsafe { NSPasteboardTypeString });
}
fn short(address: &str) -> &str {
    address.trim_start_matches("https://").trim_end_matches('/')
}
fn heading(s: &State) -> String {
    if s.link.is_empty() {
        return t("Starting…", "Đang khởi động…").into();
    }
    match s.phones {
        0 => t("Server is running", "Server đang chạy").into(),
        1 => t("1 phone connected", "1 điện thoại đang điều khiển").into(),
        n => format!("{n} {}", t("phones connected", "điện thoại đang điều khiển")),
    }
}
fn symbol(name: &str) -> Option<Retained<NSImage>> {
    let i = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), Some(&NSString::from_str("Remote Simulator")))?;
    i.setTemplate(true);
    Some(i)
}
fn qr_svg(link: &str) -> Option<String> {
    let code = qrcode::QrCode::with_error_correction_level(link, qrcode::EcLevel::L).ok()?;
    let (n, side) = (code.width(), code.width() + 8);
    let dark: String = code.to_colors().iter().enumerate().filter(|(_, c)| **c == qrcode::Color::Dark).map(|(i, _)| format!("M{} {}h1v1h-1z", i % n + 4, i / n + 4)).collect();
    Some(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{QR_SIDE}\" height=\"{QR_SIDE}\" viewBox=\"0 0 {side} {side}\" shape-rendering=\"crispEdges\"><rect width=\"{side}\" height=\"{side}\" fill=\"#fff\"/><path d=\"{dark}\"/></svg>"))
}

impl Bar {
    fn refresh(&self) {
        let v = self.ivars();
        let (state, mut notice) = {
            let mut s = v.shared.lock().unwrap();
            (s.state.clone(), s.notice.take())
        };
        if let Some(s) = state.filter(|s| v.shown.borrow().as_ref() != Some(s)) {
            v.head.setTitle(&NSString::from_str(&heading(&s)));
            let ready = !s.link.is_empty();
            v.lan.setTitle(&NSString::from_str(&format!("Wi-Fi: {}", if ready { short(&s.lan) } else { "…" })));
            v.lan.setEnabled(ready);
            v.qr.setEnabled(ready);
            let remote = s.remote.as_deref().map_or(if s.switch == Some(true) { t("connecting…", "đang kết nối…") } else { t("off", "đang tắt") }, short);
            v.switch.setHidden(s.switch.is_none());
            v.switch.setTitle(&NSString::from_str(if s.switch == Some(true) { t("Turn Off Remote Access", "Tắt kết nối từ xa") } else { t("Turn On Remote Access", "Bật kết nối từ xa") }));
            if v.shown.borrow().as_ref().is_some_and(|old| old.no_cloudflared < s.no_cloudflared) {
                notice = Some(t("Remote access needs cloudflared. Install it with:\n\nbrew install cloudflared", "Kết nối từ xa cần cloudflared. Cài bằng lệnh:\n\nbrew install cloudflared").into());
            }
            v.remote.setTitle(&NSString::from_str(&format!("{}: {remote}", t("Remote", "Từ xa"))));
            v.remote.setEnabled(s.remote.is_some());
            if let Some(b) = v.icon.button(self.mtm()) {
                b.setImage(symbol(if s.phones > 0 { "iphone.radiowaves.left.and.right" } else { "iphone" }).as_deref());
            }
            if v.shown.borrow().as_ref().is_none_or(|old| old.link != s.link)
                && let Some(svg) = qr_svg(&s.link)
            {
                v.code.setImage(NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(svg.as_bytes())).as_deref());
            }
            *v.shown.borrow_mut() = Some(s);
        }
        if v.shown.borrow().is_some() && fs::remove_file(v.config.join(POP_UP)).is_ok() {
            // Mở menu ngoài lượt của đồng hồ này, nếu không đồng hồ đứng tới khi đóng menu.
            let _: () = unsafe { msg_send![self, performSelector: sel!(popUp:), withObject: None::<&AnyObject>, afterDelay: 0.0f64] };
        }
        if let Some(text) = notice {
            self.set_updating(false);
            alert(self.mtm(), &text);
        }
    }
    fn set_updating(&self, on: bool) {
        let v = self.ivars();
        v.updating.set(on);
        v.update.setEnabled(!on);
        v.update.setTitle(&NSString::from_str(if on { t("Checking for updates…", "Đang kiểm tra bản mới…") } else { t("Check for Updates", "Kiểm tra bản mới") }));
    }
    fn start_update(&self) {
        if self.ivars().updating.get() {
            return;
        }
        self.set_updating(true);
        let (shared, log) = (self.ivars().shared.clone(), self.ivars().config.join("update.log"));
        std::thread::spawn(move || {
            // Ghi ra tệp chứ không qua ống: có bản mới thì server chạy lại và icon này tắt trước khi lệnh xong.
            let ran = (|| {
                let out = File::create(&log)?;
                Command::new(std::env::current_exe()?).arg("update").process_group(0).stdin(Stdio::null()).stderr(out.try_clone()?).stdout(out).status()
            })();
            let text = match ran {
                Ok(_) => fs::read_to_string(&log).unwrap_or_default().trim().to_owned(),
                Err(e) => e.to_string(),
            };
            shared.lock().unwrap().notice = Some(text);
        });
    }
}

pub fn run(opt: &Options) -> Any<()> {
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    let shared = Arc::new(Mutex::new(Shared::default()));
    let feed = shared.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(s) = serde_json::from_str(&line) {
                feed.lock().unwrap().state = Some(s);
            }
        }
        std::process::exit(0);
    });

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let item = |title: &str, action| unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), action, &NSString::new())
    };
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);

    let head = item("Remote Simulator", None);
    head.setEnabled(false);
    let (lan, remote) = (item("Wi-Fi", Some(sel!(copyLan:))), item(t("Remote", "Từ xa"), Some(sel!(copyRemote:))));
    let switch = item(t("Turn On Remote Access", "Bật kết nối từ xa"), Some(sel!(toggleRemote:)));
    let hint = NSString::from_str(t("Click to copy", "Bấm để chép"));
    lan.setToolTip(Some(&hint));
    remote.setToolTip(Some(&hint));

    let side = QR_SIDE as f64;
    let code = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(side, side)));
    let picture = item("", None);
    picture.setView(Some(&code));
    let warning = item(t("Full control of the simulators. Do not share.", "Cho toàn quyền điều khiển, đừng chia sẻ."), None);
    warning.setEnabled(false);
    let codes = NSMenu::new(mtm);
    codes.setAutoenablesItems(false);
    codes.addItem(&picture);
    codes.addItem(&warning);
    let qr = item(t("Pairing QR Code", "Mã QR ghép nối"), None);
    qr.setSubmenu(Some(&codes));

    let bugs = item(t("Open Bug Reports Folder", "Mở thư mục bug"), Some(sel!(openBugs:)));
    let update = item(t("Check for Updates", "Kiểm tra bản mới"), Some(sel!(update:)));
    // Bản build từ mã nguồn cập nhật bằng git.
    update.setHidden(std::env::var_os("REMOTE_SIM_LAUNCHER").is_some());
    let version = item(&format!("{} {}", t("Version", "Phiên bản"), env!("CARGO_PKG_VERSION")), None);
    version.setEnabled(false);
    let (restart, stop) = (item(t("Restart Server", "Chạy lại server"), Some(sel!(restart:))), item(t("Stop Server", "Dừng server"), Some(sel!(stop:))));

    let gap = || NSMenuItem::separatorItem(mtm);
    for i in [&head, &lan, &remote, &switch, &gap(), &qr, &bugs, &gap(), &version, &update, &gap(), &restart, &stop] {
        menu.addItem(i);
    }

    let icon = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(b) = icon.button(mtm) {
        b.setImage(symbol("iphone").as_deref());
        b.setToolTip(Some(&NSString::from_str("Remote Simulator")));
    }
    icon.setMenu(Some(&menu));

    let ivars = Ivars {
        shared,
        shown: RefCell::default(),
        updating: Cell::new(false),
        reports: opt.reports_dir.clone(),
        config: opt.config(),
        label: std::env::var("XPC_SERVICE_NAME").unwrap_or("com.remotesim.server".into()),
        icon,
        head,
        lan: lan.clone(),
        remote: remote.clone(),
        switch: switch.clone(),
        update: update.clone(),
        qr: qr.clone(),
        code,
    };
    let bar: Retained<Bar> = unsafe { msg_send![super(Bar::alloc(mtm).set_ivars(ivars)), init] };
    for i in [&lan, &remote, &switch, &bugs, &update, &restart, &stop] {
        unsafe { i.setTarget(Some(&bar)) };
    }
    let timer = unsafe { NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(0.5, &bar, sel!(tick:), None, true) };
    // Chạy cả khi menu đang mở.
    unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
    app.run();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_has_quiet_zone() {
        let svg = qr_svg("https://example.com/#d=abc").unwrap();
        assert!(svg.contains("fill=\"#fff\"") && svg.contains("M4 4h1v1h-1z")); // góc trên trái luôn đậm, sau lề 4 ô
        assert_eq!(short("https://a.local:7443"), "a.local:7443");
    }
}
