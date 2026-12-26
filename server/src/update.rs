//! `remote-simulator update`: chạy lại đúng tệp cài đặt công khai, tệp đó kiểm mã băm và chạy lại server nền.
use std::{
    env,
    io::Write,
    process::{Command, Stdio},
};

use crate::{say, t};

const INSTALLER: &str = "https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/install.sh";

type Outcome = std::result::Result<(), Box<dyn std::error::Error + Send + Sync>>;

pub fn run() -> Outcome {
    if let Ok(launcher) = env::var("REMOTE_SIM_LAUNCHER") {
        let folder = launcher.trim_end_matches("/start.sh");
        say!("This copy was built from source. To update it, run:\n  cd '{}' && git pull && ./start.sh start", "Bản này build từ mã nguồn. Muốn cập nhật thì chạy:\n  cd '{}' && git pull && ./start.sh start", folder);
        return Ok(());
    }
    let url = env::var("IRS_INSTALLER").unwrap_or_else(|_| INSTALLER.into());
    let got = Command::new("curl").args(["-fsSL", "--retry", "3", "--max-time", "60", &url]).stdin(Stdio::null()).output()?;
    let script = String::from_utf8(got.stdout).unwrap_or_default();
    let Some(latest) = version_in(&script).filter(|_| got.status.success()) else {
        return Err(t("Could not check for a new version. Check the network and try again.", "Không kiểm tra được bản mới. Xem lại mạng rồi thử lại.").into());
    };
    let current = env!("CARGO_PKG_VERSION");
    if numbers(latest) <= numbers(current) {
        say!("{} is already the latest version.", "{} đã là bản mới nhất.", current);
        return Ok(());
    }
    say!("Updating {} to {}…", "Đang cập nhật {} lên {}…", current, latest);
    let exe = env::current_exe()?.canonicalize()?;
    let mut sh = Command::new("sh").env("IRS_BIN", exe.parent().ok_or("no folder")?).stdin(Stdio::piped()).spawn()?;
    sh.stdin.take().ok_or("no stdin")?.write_all(script.as_bytes())?;
    if !sh.wait()?.success() {
        return Err(t("The update did not finish. Run the command again to retry.", "Cập nhật chưa xong. Chạy lại lệnh này để thử lại.").into());
    }
    say!("If the server is open in a Terminal window, press Ctrl+C there and run it again.", "Nếu server đang mở trong một cửa sổ Terminal thì bấm Ctrl+C ở đó rồi chạy lại.");
    Ok(())
}

fn version_in(script: &str) -> Option<&str> {
    script.lines().find_map(|l| l.strip_prefix("VERSION=")).filter(|v| numbers(v).len() == 3)
}
fn numbers(v: &str) -> Vec<u32> {
    v.split('.').map_while(|n| n.parse().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(version_in("#!/bin/sh\nVERSION=0.10.2\nSHA256=1"), Some("0.10.2"));
        assert_eq!(version_in("<html>VERSION=1.2.3"), None);
        assert_eq!(version_in("VERSION=\n"), None);
        assert!(numbers("0.10.0") > numbers("0.9.9"));
        assert!(numbers("0.4.2") <= numbers("0.4.2"));
        // Tệp cài trong repo phải đọc được.
        assert!(version_in(include_str!("../../install.sh")).is_some());
    }
}
