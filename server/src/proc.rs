//! Lỗi dùng chung và chạy lệnh con.
use std::{ffi::OsStr, path::Path, process::Stdio, time::Duration};

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;
use tokio::{
    io::AsyncWriteExt,
    process::{Child, Command},
    time::timeout,
};

/// Lỗi trả về cho app. Câu chữ là tiếng Việt cố định vì app dùng nó làm khoá dịch.
#[derive(Debug)]
pub struct Error {
    pub status: StatusCode,
    pub message: String,
}
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn http(status: StatusCode, message: impl Into<String>) -> Self {
        Self { status, message: message.into() }
    }
    pub fn bad(message: impl Into<String>) -> Self {
        Self::http(StatusCode::BAD_REQUEST, message)
    }
    /// Lệnh con hoặc máy ảo không làm được việc.
    pub fn command(message: impl Into<String>) -> Self {
        Self::http(StatusCode::SERVICE_UNAVAILABLE, message)
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        eprintln!("I/O: {e}");
        Self::http(StatusCode::INTERNAL_SERVER_ERROR, format!("Lỗi trên máy Mac: {e}"))
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"error": self.message}))).into_response()
    }
}

/// Mọi tiến trình con đều bị tắt khi biến giữ nó mất đi, nên không thể bị bỏ quên.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    c
}

pub struct Run {
    cmd: Command,
    name: String,
    input: Option<Vec<u8>>,
    limit: Duration,
    check: bool,
}

pub fn run(program: impl AsRef<OsStr>) -> Run {
    let name = Path::new(program.as_ref()).file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut cmd = command(program);
    cmd.env("LANG", "en_US.UTF-8").stdout(Stdio::piped()).stderr(Stdio::piped());
    Run { cmd, name, input: None, limit: Duration::from_secs(30), check: true }
}
pub fn simctl() -> Run {
    run("xcrun").arg("simctl")
}

impl Run {
    pub fn arg(mut self, a: impl AsRef<OsStr>) -> Self {
        self.cmd.arg(a);
        self
    }
    pub fn args<S: AsRef<OsStr>>(mut self, a: impl IntoIterator<Item = S>) -> Self {
        self.cmd.args(a);
        self
    }
    pub fn input(mut self, data: Vec<u8>) -> Self {
        self.cmd.stdin(Stdio::piped());
        self.input = Some(data);
        self
    }
    pub fn limit(mut self, seconds: u64) -> Self {
        self.limit = Duration::from_secs(seconds);
        self
    }
    /// Không coi mã thoát khác 0 là lỗi.
    pub fn lenient(mut self) -> Self {
        self.check = false;
        self
    }
    pub async fn output(mut self) -> Result<Vec<u8>> {
        let mut child = self.cmd.spawn()?;
        if let (Some(data), Some(mut stdin)) = (self.input.take(), child.stdin.take()) {
            tokio::spawn(async move {
                let _ = stdin.write_all(&data).await;
            });
        }
        let out = timeout(self.limit, child.wait_with_output())
            .await
            .map_err(|_| Error::command(format!("{} không trả lời sau {} giây", self.name, self.limit.as_secs())))??;
        if self.check && !out.status.success() {
            let text = String::from_utf8_lossy(if out.stderr.is_empty() { &out.stdout } else { &out.stderr }).trim().to_owned();
            let skip = text.chars().count().saturating_sub(800);
            let text: String = text.chars().skip(skip).collect();
            return Err(Error::command(if text.is_empty() { format!("Lệnh lỗi, mã {}", out.status.code().unwrap_or(-1)) } else { text }));
        }
        Ok(out.stdout)
    }
    pub async fn text(self) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.output().await?).into_owned())
    }
}

pub fn signal(child: &Child, sig: i32) {
    if let Some(pid) = child.id() {
        // SAFETY: chỉ gửi tín hiệu tới tiến trình con chưa được thu hồi, nên pid còn đúng.
        unsafe { libc::kill(pid as i32, sig) };
    }
}

/// Báo dừng nhẹ nhàng, quá hạn thì buộc tắt.
pub async fn stop(child: &mut Child, sig: i32, seconds: u64) {
    signal(child, sig);
    if timeout(Duration::from_secs(seconds), child.wait()).await.is_err() {
        let _ = child.kill().await;
    }
}
