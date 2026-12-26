//! Remote Simulator.app trong danh sách ứng dụng của Mac: bấm vào là server chạy nền với đúng tuỳ chọn của lần `start` gần nhất.
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use crate::{mcp::shell_word, t};

type Any<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const ID: &str = "com.remotesim.server.app";
const ICON: &[u8] = include_bytes!("../assets/AppIcon.icns");

/// `/Applications` nếu ghi được (tài khoản quản trị), không thì thư mục riêng của người dùng.
fn place() -> PathBuf {
    let name = "Remote Simulator.app";
    if let Some(dir) = env::var_os("REMOTE_SIM_APP_DIR") {
        return PathBuf::from(dir).join(name);
    }
    let own = env::home_dir().unwrap_or_default().join("Applications").join(name);
    let writable = unsafe { libc::access(c"/Applications".as_ptr(), libc::W_OK) } == 0;
    if writable && !own.exists() { Path::new("/Applications").join(name) } else { own }
}
fn info() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{ID}</string>
<key>CFBundleName</key><string>Remote Simulator</string>
<key>CFBundleExecutable</key><string>open</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>{}</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>LSArchitecturePriority</key><array><string>arm64</string></array>
<key>LSUIElement</key><true/>
</dict></plist>
"#,
        env!("CARGO_PKG_VERSION")
    )
}
fn script(args: &[String], vars: &[(&str, String)]) -> String {
    let vars: String = vars.iter().map(|(k, v)| format!("export {k}={}\n", shell_word(v))).collect();
    let rest: Vec<_> = args[1..].iter().map(|a| shell_word(a)).collect();
    format!("#!/bin/sh\n{vars}exec {} open {}\n", shell_word(&args[0]), rest.join(" "))
}

/// `replace` = false: đã có rồi thì giữ nguyên, để cài bản mới không làm mất tuỳ chọn đã chọn.
pub fn install(args: &[String], vars: &[(&str, String)], replace: bool) -> Any<PathBuf> {
    let app = place();
    let (contents, plist) = (app.join("Contents"), app.join("Contents/Info.plist"));
    if app.exists() && !fs::read_to_string(&plist).is_ok_and(|p| p.contains(ID)) {
        return Err(format!("{}: {}", t("another app is already there", "đã có một app khác ở đó"), app.display()).into());
    }
    let run = contents.join("MacOS/open");
    let keep = !replace && run.exists();
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::create_dir_all(contents.join("Resources"))?;
    fs::write(contents.join("Resources/AppIcon.icns"), ICON)?;
    fs::write(plist, info())?;
    if !keep {
        fs::write(&run, script(args, vars))?;
        fs::set_permissions(&run, fs::Permissions::from_mode(0o755))?;
    }
    Ok(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_keeps_words() {
        let args = ["/a b/rs", "--mailbox=", "--device", "avd-It's"].map(String::from);
        let text = script(&args, &[("PATH", "/x y:/z\n$HOME".into())]);
        // Chạy thật bằng sh, thay lệnh bằng printf để xem từng từ.
        let text = text.replace("exec '/a b/rs'", "printf '%s|' \"$PATH\"");
        let out = std::process::Command::new("/bin/sh").args(["-c", &text]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "/x y:/z\n$HOME|open|--mailbox=|--device|avd-It's|");
    }
}
