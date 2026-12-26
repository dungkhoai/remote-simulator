//! Các đường dẫn HTTP và báo cáo bug.
use std::{collections::HashMap, path::Path, sync::Arc, time::Duration};

use axum::{
    Json,
    body::{Body, Bytes},
    extract::{FromRequestParts, Path as UrlPath, Query, RawPathParams, Request, State},
    http::{StatusCode, header, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::Local;
use regex::Regex;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::time::{sleep, timeout};
use tokio_util::io::ReaderStream;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{
    App, Machine, android,
    device::{Device, Foreground, Recording},
    mcp,
    proc::{Error, Result, command, run, simctl, stop},
    setup::baguette,
};

fn regex(p: &str) -> Regex {
    Regex::new(p).unwrap()
}
fn ok() -> Response {
    Json(json!({"ok": true})).into_response()
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

/// Máy ảo ghi trong đường dẫn hoặc trong `?device=`.
pub struct Target(pub Machine);
impl FromRequestParts<Arc<App>> for Target {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self> {
        let path = RawPathParams::from_request_parts(parts, app).await.ok();
        let id = path.iter().flatten().find(|(k, _)| *k == "udid").map(|(_, v)| v.to_owned());
        let id = match id {
            Some(id) => Some(id),
            None => Query::<HashMap<String, String>>::from_request_parts(parts, app).await.ok().and_then(|mut q| q.remove("device")),
        };
        app.device(&id.unwrap_or_default()).map(Target)
    }
}

pub fn is_udid(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() })
}
fn parse(body: &Bytes) -> Result<Value> {
    let v = if body.is_empty() { json!({}) } else { serde_json::from_slice(body).unwrap_or(Value::Null) };
    if v.is_object() { Ok(v) } else { Err(Error::bad("JSON không hợp lệ")) }
}

/// Mọi request đều phải có token. So sánh trong thời gian cố định.
pub async fn guard(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    let sent = req.headers().get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).and_then(|h| h.split_once(' '));
    let valid = sent.is_some_and(|(kind, token)| {
        kind.eq_ignore_ascii_case("bearer") && bool::from(Sha256::digest(token.trim()).as_slice().ct_eq(&app.token_hash))
    });
    if !valid {
        return Error::http(StatusCode::UNAUTHORIZED, "Sai hoặc thiếu token").into_response();
    }
    // Chạy tách ra để điện thoại mất mạng giữa chừng không cắt ngang việc đang làm, như bật máy ảo.
    tokio::spawn(next.run(req)).await.unwrap_or_else(|e| {
        eprintln!("{e}");
        Error::http(StatusCode::INTERNAL_SERVER_ERROR, "Lỗi trên máy Mac").into_response()
    })
}
pub async fn missing() -> Error {
    Error::http(StatusCode::NOT_FOUND, "Không có đường dẫn này")
}

// ── Danh sách, bật, tắt ─────────────────────────────────────────────
fn os_name(runtime: &str) -> String {
    let p: Vec<_> = runtime.rsplit('.').next().unwrap_or_default().split('-').collect();
    format!("{} {}", p[0], p[1..p.len().min(3)].join("."))
}
async fn simulators() -> Result<Vec<Value>> {
    let raw: Value = serde_json::from_slice(&simctl().args(["list", "devices", "available", "-j"]).output().await?)
        .map_err(|_| Error::command("Không đọc được danh sách máy ảo"))?;
    let mut found = Vec::new();
    for (runtime, list) in raw["devices"].as_object().into_iter().flatten().filter(|(rt, _)| rt.contains(".iOS-")) {
        for d in list.as_array().into_iter().flatten() {
            // Không dùng máy gập.
            if !text(&d["deviceTypeIdentifier"]).contains("iPhone-Duo") {
                found.push(json!({"device": d["udid"], "name": d["name"], "runtime": runtime, "state": d["state"]}));
            }
        }
    }
    Ok(found)
}
async fn is_booted(udid: &str) -> Result<bool> {
    let all = simulators().await?;
    let d = all.iter().find(|d| d["device"] == udid).ok_or_else(|| Error::http(StatusCode::NOT_FOUND, "Không có simulator này"))?;
    Ok(d["state"] == "Booted")
}
pub async fn boot(m: &Machine) -> Result<()> {
    match m {
        Machine::Ios(d) if !is_booted(&d.udid).await? => run(baguette()).args(["boot", "--udid", &d.udid]).limit(110).output().await.map(drop),
        Machine::Ios(_) => Ok(()),
        Machine::Android(p) => p.boot().await,
    }
}
pub async fn grid() -> Result<Response> {
    let ios = async { if crate::LINUX { Ok(vec![]) } else { simulators().await } };
    let (ios, android) = tokio::join!(ios, android::list());
    let mut all = ios?;
    all.extend(android);
    all.sort_by_key(|d| d["state"] != "Booted");
    Ok(Json(json!({"devices": all})).into_response())
}
pub async fn start(State(app): State<Arc<App>>, body: Bytes) -> Result<Response> {
    boot(&app.device(text(&parse(&body)?["udid"]))?).await?;
    Ok(ok())
}
pub async fn shutdown(State(app): State<Arc<App>>, body: Bytes) -> Result<Response> {
    match app.device(text(&parse(&body)?["udid"]))? {
        Machine::Android(p) => p.shutdown().await?,
        Machine::Ios(d) => {
            d.close().await;
            if is_booted(&d.udid).await? {
                simctl().args(["shutdown", &d.udid]).limit(60).output().await?;
            }
        }
    }
    Ok(ok())
}
pub async fn info(State(app): State<Arc<App>>) -> Response {
    Json(json!({"name": app.name, "publicURL": *app.public.lock().unwrap(), "mailbox": app.mailbox})).into_response()
}

// ── Ảnh và video ────────────────────────────────────────────────────
pub async fn screenshot(Target(dev): Target) -> Result<Response> {
    let dev = match dev {
        Machine::Ios(d) => d,
        Machine::Android(p) => return Ok(([(header::CONTENT_TYPE, "image/png")], p.screenshot().await?).into_response()),
    };
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("s.jpg");
    // Ảnh thô theo chiều dọc như luồng hình; app tự xoay. (simctl thì đã xoay sẵn.)
    run(baguette()).args(["screenshot", "--udid", &dev.udid, "--quality", "0.92", "--output"]).arg(&file).output().await?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg")], tokio::fs::read(&file).await?).into_response())
}
pub async fn record_start(Target(dev): Target) -> Result<Response> {
    let mut slot = match &dev {
        Machine::Ios(d) => d.recording.lock().await,
        Machine::Android(p) => p.recording.lock().await,
    };
    if let Some(r) = slot.as_mut() && r.child.try_wait()?.is_none() {
        return Err(Error::http(StatusCode::CONFLICT, "Đang quay rồi"));
    }
    let dir = tempfile::Builder::new().prefix("remote-sim-").tempdir()?;
    let file = dir.path().join("video.mp4");
    let mut child = match &dev {
        Machine::Ios(d) => command(baguette()).args(["record", "--udid", &d.udid, "--output"]).arg(&file).spawn()?,
        Machine::Android(p) => p.record().await?,
    };
    if timeout(Duration::from_secs(1), child.wait()).await.is_ok() {
        return Err(Error::command("Không quay được màn hình"));
    }
    *slot = Some(Recording { child, dir, file });
    Ok(ok())
}
pub async fn record_stop(Target(dev): Target) -> Result<Response> {
    let r = match &dev {
        Machine::Ios(d) => d.recording.lock().await.take(),
        Machine::Android(p) => p.recording.lock().await.take(),
    };
    let mut r = r.ok_or_else(|| Error::http(StatusCode::CONFLICT, "Chưa quay"))?;
    match &dev {
        Machine::Ios(_) => stop(&mut r.child, libc::SIGINT, 20).await,
        Machine::Android(p) => p.stop_recording(&mut r).await?,
    }
    let file = tokio::fs::File::open(&r.file).await.map_err(|_| Error::command("Không lưu được video"))?;
    let size = file.metadata().await?.len();
    if size == 0 {
        return Err(Error::command("Không lưu được video"));
    }
    drop(r.dir); // tệp đã mở vẫn đọc được sau khi xoá thư mục
    let head = [(header::CONTENT_TYPE, "video/mp4".to_owned()), (header::CONTENT_LENGTH, size.to_string())];
    Ok((head, Body::from_stream(ReaderStream::with_capacity(file, 256 * 1024))).into_response())
}

// ── Nhập chữ ────────────────────────────────────────────────────────
pub async fn pasteboard(Target(dev): Target, body: Bytes) -> Result<Response> {
    // Không dùng `simctl pbcopy`: khi Device Hub đang mở, nó báo thành công mà không ghi gì.
    let body = parse(&body)?;
    let t = text(&body["text"]);
    let dev = match dev {
        Machine::Ios(d) => d,
        Machine::Android(p) => return p.clipboard(t, false).await.map(|_| ok()),
    };
    let msg = json!({"type": "paste", "text": t, "press": false});
    dev.hand.must(&msg, Duration::from_secs(15), "Không ghi được bảng nhớ của máy ảo").await?;
    Ok(ok())
}
/// Nhập cả đoạn chữ vào ô đang chọn trên máy ảo.
pub async fn type_text(Target(dev): Target, body: Bytes) -> Result<Response> {
    let body = parse(&body)?;
    let t = text(&body["text"]);
    let dev = match dev {
        Machine::Ios(d) => d,
        Machine::Android(p) => return p.type_text(t).await.map(|_| ok()),
    };
    let msg = if !dev.check_blocked().await {
        json!({"type": "paste", "text": t, "press": true}) // dán thì nhập được cả tiếng Việt và emoji
    } else if t.is_ascii() {
        json!({"type": "type", "text": t}) // Device Hub chiếm máy thì Cmd+V bị mất, phím thường vẫn vào
    } else {
        return Err(Error::command("Device Hub đang mở, chỉ gửi được chữ không dấu."));
    };
    dev.hand.must(&msg, Duration::from_secs(15 + t.len() as u64 / 10), "Không gửi được chữ").await?;
    Ok(ok())
}

const KEYBOARD: [&str; 2] = ["com.apple.keyboard.preferences", "AutomaticMinimizationEnabled"];
/// iOS tự thu bàn phím ảo khi thấy có bàn phím cứng (máy ảo luôn có). Giá trị 0 là không thu, tức bàn phím hiện.
async fn keyboard_shown(dev: &Device) -> Result<bool> {
    Ok(simctl().args(["spawn", &dev.udid, "defaults", "read"]).args(KEYBOARD).lenient().text().await?.trim() == "0")
}
pub async fn keyboard(Target(dev): Target) -> Result<Response> {
    let on = match dev {
        Machine::Ios(d) => keyboard_shown(&d).await?,
        Machine::Android(p) => p.keyboard().await?,
    };
    Ok(Json(json!({"on": on})).into_response())
}
pub async fn set_keyboard(Target(dev): Target, body: Bytes) -> Result<Response> {
    let on = parse(&body)?["on"].as_bool().ok_or_else(|| Error::bad("Thiếu giá trị on"))?;
    match &dev {
        Machine::Android(p) => p.set_keyboard(on).await?,
        Machine::Ios(d) if keyboard_shown(d).await? != on => {
            // Nút này đổi ngay trên ô đang chọn; không có ô nào đang chọn thì có thể không ăn, khi đó ghi thẳng thiết lập.
            d.hand.ask(&json!({"type": "button", "button": "software-keyboard"}), Duration::from_secs(15)).await?;
            sleep(Duration::from_millis(500)).await;
            if keyboard_shown(d).await? != on {
                simctl().args(["spawn", &d.udid, "defaults", "write"]).args(KEYBOARD).args(["-bool", if on { "NO" } else { "YES" }]).output().await?;
            }
        }
        Machine::Ios(_) => {}
    }
    keyboard(Target(dev)).await
}

// ── App ─────────────────────────────────────────────────────────────
pub async fn open_url(Target(dev): Target, body: Bytes) -> Result<Response> {
    let body = parse(&body)?;
    let url = text(&body["url"]);
    if !regex(r"^[A-Za-z][A-Za-z0-9+.-]*:").is_match(url) {
        return Err(Error::bad("Liên kết không hợp lệ"));
    }
    match dev {
        Machine::Ios(d) => simctl().args(["openurl", &d.udid, url]).output().await.map(drop)?,
        Machine::Android(p) => p.open_url(url).await?,
    }
    Ok(ok())
}
pub async fn stats(Target(dev): Target) -> Result<Response> {
    let dev = match dev {
        Machine::Ios(d) => d,
        Machine::Android(p) => return Ok(Json(p.stats().await?).into_response()),
    };
    let app = dev.foreground(Duration::from_secs(1)).await?;
    let out = run("ps").args(["-o", "%cpu=,rss=", "-p", &app.pid.to_string()]).text().await?.replace(',', ".");
    let n: Vec<f64> = out.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    let [cpu, rss] = n[..] else { return Err(Error::command("App vừa đóng")) };
    Ok(Json(json!({"bundleId": app.bundle, "cpu": cpu, "memoryMB": (rss / 1024.0).round() as u64})).into_response())
}
pub async fn apps(Target(dev): Target) -> Result<Response> {
    let dev = match dev {
        Machine::Ios(d) => d,
        Machine::Android(p) => return Ok(Json(json!({"apps": p.apps().await?})).into_response()),
    };
    let raw = simctl().args(["listapps", &dev.udid]).output().await?;
    let raw = run("plutil").args(["-convert", "json", "-o", "-", "-"]).input(raw).output().await?;
    let all: Map<String, Value> = serde_json::from_slice(&raw).map_err(|_| Error::command("Không đọc được danh sách app"))?;
    let mut out: Vec<(String, Value)> = all
        .values()
        .filter(|a| a["ApplicationType"] == "User")
        .map(|a| {
            let id = text(&a["CFBundleIdentifier"]);
            let name = ["CFBundleDisplayName", "CFBundleName"].iter().map(|k| text(&a[*k])).find(|n| !n.is_empty()).unwrap_or(id);
            (name.to_lowercase(), json!({"bundleId": id, "name": name}))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(Json(json!({"apps": out.into_iter().map(|a| a.1).collect::<Vec<_>>()})).into_response())
}
pub async fn launch(Target(dev): Target, body: Bytes) -> Result<Response> {
    let body = parse(&body)?;
    let bundle = text(&body["bundleId"]);
    let dev = match dev {
        Machine::Ios(d) => d,
        Machine::Android(p) => return p.launch(bundle).await.map(|_| ok()),
    };
    if !regex(r"^[A-Za-z0-9][A-Za-z0-9.-]{0,199}$").is_match(bundle) {
        return Err(Error::bad("Bundle ID không hợp lệ"));
    }
    simctl().args(["launch", "--terminate-running-process", &dev.udid, bundle]).output().await?;
    Ok(ok())
}
pub async fn repair(Target(dev): Target) -> Result<Response> {
    let dev = match dev {
        Machine::Ios(d) => d,
        Machine::Android(p) => {
            p.disconnect(); // mở lại phiên điều khiển ở lần dùng kế tiếp
            return Ok(ok());
        },
    };
    run(baguette()).args(["heal", "--udid", &dev.udid]).limit(90).output().await?;
    dev.disconnect();
    dev.check_blocked().await;
    Ok(ok())
}

// ── Lịch sử bug ─────────────────────────────────────────────────────
/// Đọc tệp ở luồng riêng vì có thể có hàng trăm báo cáo.
async fn reports<T: Send + 'static>(app: Arc<App>, f: impl FnOnce(&Path) -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(move || f(&app.opt.reports_dir)).await.map_err(|_| Error::http(StatusCode::INTERNAL_SERVER_ERROR, "Lỗi trên máy Mac"))
}
fn no_bug() -> Error {
    Error::http(StatusCode::NOT_FOUND, "Không có bug này")
}
pub async fn bugs(State(app): State<Arc<App>>) -> Result<Response> {
    Ok(Json(reports(app, mcp::history).await?).into_response())
}
pub async fn bug_item(State(app): State<Arc<App>>, UrlPath(id): UrlPath<String>) -> Result<Response> {
    reports(app, move |r| mcp::history_item(r, &id)).await?.map(|b| Json(b).into_response()).ok_or_else(no_bug)
}
pub async fn bug_status(State(app): State<Arc<App>>, UrlPath(id): UrlPath<String>, body: Bytes) -> Result<Response> {
    let new = text(&parse(&body)?["status"]).to_owned();
    reports(app, move |r| mcp::set_status(r, &id, &new)).await?.map_err(Error::bad)?;
    Ok(ok())
}
/// Trả lại bug sau khi sửa, vì server có thể đổi tiêu đề theo ghi chú.
pub async fn bug_edit(State(app): State<Arc<App>>, UrlPath(id): UrlPath<String>, body: Bytes) -> Result<Response> {
    let new = parse(&body)?;
    let bug = reports(app, move |r| mcp::edit(r, &id, &new).map(|()| mcp::history_item(r, &id))).await?.map_err(Error::bad)?;
    bug.map(|b| Json(b).into_response()).ok_or_else(no_bug)
}
pub async fn bug_delete(State(app): State<Arc<App>>, UrlPath(id): UrlPath<String>) -> Result<Response> {
    reports(app, move |r| mcp::delete(r, &id)).await?.map_err(Error::bad)?;
    Ok(ok())
}
pub async fn bug_image(State(app): State<Arc<App>>, UrlPath((id, file)): UrlPath<(String, String)>) -> Result<Response> {
    let jpeg = reports(app, move |r| mcp::history_image(r, &id, &file)).await?.ok_or_else(no_bug)?;
    // Ảnh của một báo cáo không bao giờ đổi.
    Ok(([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "private, max-age=86400, immutable")], jpeg).into_response())
}

/// MCP kiểu Streamable HTTP, mỗi yêu cầu một câu trả lời JSON.
pub async fn mcp_http(State(app): State<Arc<App>>, body: Bytes) -> Response {
    let reply = tokio::task::spawn_blocking(move || mcp::respond(&app.opt.reports_dir, serde_json::from_slice(&body).unwrap_or(Value::Null))).await;
    match reply {
        Ok(Some(r)) => Json(r).into_response(),
        _ => StatusCode::ACCEPTED.into_response(),
    }
}

// ── Log và báo cáo bug ──────────────────────────────────────────────
pub fn predicate(process: &str) -> String {
    format!("process == \"{}\"", process.replace('\\', "\\\\").replace('"', "\\\""))
}
pub fn slim(line: &[u8]) -> Option<Value> {
    let e: Value = serde_json::from_slice(line).ok()?;
    if e["eventType"] != "logEvent" {
        return None;
    }
    let level = Some(text(&e["messageType"])).filter(|l| !l.is_empty()).unwrap_or("Default");
    let message: String = text(&e["eventMessage"]).chars().take(4000).collect();
    Some(json!({"t": text(&e["timestamp"]).get(11..23).unwrap_or(""), "l": level, "s": text(&e["subsystem"]), "m": message}))
}
fn slug(title: &str) -> String {
    let plain: String = title.replace('đ', "d").replace('Đ', "D").nfd().filter(|c| !is_combining_mark(*c)).collect();
    let s = regex("[^a-z0-9]+").replace_all(&plain.to_lowercase(), "-").trim_matches('-').chars().take(40).collect::<String>();
    let s = s.trim_matches('-');
    if s.is_empty() { "bug".into() } else { s.into() }
}
async fn version(dev: &Device, app: &Foreground) -> Option<String> {
    let info = simctl().args(["appinfo", &dev.udid, app.bundle.as_ref()?]).lenient().text().await.ok()?;
    let get = |k: &str| regex(&format!(r#"{k}\s*=\s*"?([^";\n]+)"#)).captures(&info).map(|c| c[1].trim().to_owned());
    let parts = [get("CFBundleShortVersionString"), get("CFBundleVersion").map(|b| format!("({b})"))];
    Some(parts.into_iter().flatten().collect::<Vec<_>>().join(" "))
}
async fn recent_log(dev: &Device, app: &Foreground) -> Vec<Value> {
    let out = simctl()
        .args(["spawn", &dev.udid, "log", "show", "--last", "2m", "--style", "ndjson", "--info", "--debug", "--predicate", &predicate(&app.process)])
        .lenient()
        .output()
        .await
        .unwrap_or_default();
    out.split(|b| *b == b'\n').filter_map(slim).collect()
}
/// Crash của app trong 15 phút gần nhất, chép vào thư mục báo cáo.
fn copy_crashes(process: &str, folder: &Path) -> Vec<String> {
    let from = std::env::home_dir().unwrap_or_default().join("Library/Logs/DiagnosticReports");
    let recent = |f: &std::fs::DirEntry| f.metadata().ok()?.modified().ok()?.elapsed().ok().map(|a| a < Duration::from_secs(900));
    let mut found = Vec::new();
    for f in std::fs::read_dir(from).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if name.starts_with(&format!("{process}-")) && name.ends_with(".ips") && recent(&f) == Some(true) && std::fs::copy(f.path(), folder.join(&name)).is_ok() {
            found.push(name);
        }
    }
    found
}
fn image(v: &Value) -> Result<Option<Vec<u8>>> {
    v.as_str().map(|s| STANDARD.decode(s).map_err(|_| Error::bad("JSON không hợp lệ"))).transpose()
}

/// Những gì đang diễn ra trên máy ảo lúc báo bug.
struct Scene {
    device: String,
    app: Option<String>,
    lines: Vec<Value>,
    crash: Crash,
    unit: &'static str,
}
enum Crash {
    None,
    Process(String),
    Text(String),
}
async fn ios_scene(dev: &Device) -> Scene {
    let front = dev.foreground(Duration::ZERO).await.ok();
    let (devices, version, lines) = tokio::join!(
        simulators(),
        async { match &front { Some(a) => version(dev, a).await, None => None } },
        async { match &front { Some(a) => recent_log(dev, a).await, None => vec![] } },
    );
    let device = devices.ok().and_then(|all| {
        all.iter().find(|d| d["device"] == dev.udid.as_str()).map(|d| format!("{}, {}", text(&d["name"]), os_name(text(&d["runtime"]))))
    });
    Scene {
        device: device.unwrap_or_else(|| dev.udid.clone()),
        app: front.as_ref().map(|a| format!("{} {}", a.bundle.as_ref().unwrap_or(&a.process), version.unwrap_or_default()).trim().to_owned()),
        lines,
        crash: front.map_or(Crash::None, |a| Crash::Process(a.process)),
        unit: "pt",
    }
}
async fn android_scene(p: &android::Phone) -> Scene {
    let front = p.front().await.ok();
    let (device, version, lines, crash) = tokio::join!(
        p.describe(),
        async { match &front { Some(a) => p.version(a).await, None => None } },
        async { match &front { Some(a) => p.recent_log(a).await, None => vec![] } },
        async { match &front { Some(a) => p.crash(a).await, None => None } },
    );
    Scene {
        device,
        app: front.map(|a| format!("{} {}", a.package, version.unwrap_or_default()).trim().to_owned()),
        lines,
        crash: crash.map_or(Crash::None, Crash::Text),
        unit: "dp",
    }
}

pub async fn bug(State(app): State<Arc<App>>, Target(dev): Target, body: Bytes) -> Result<Response> {
    let body = parse(&body)?;
    let title = mcp::clean_title(text(&body["title"]));
    let note = mcp::clean_note(text(&body["note"]), 20_000);
    let shot = image(&body["screenshot"])?;

    let Scene { device, app: name, lines, crash, unit } = match &dev {
        Machine::Ios(d) => ios_scene(d).await,
        Machine::Android(p) => android_scene(p).await,
    };
    let now = Local::now();
    let id = format!("{}-{}", now.format("%Y-%m-%d-%H-%M-%S"), slug(&title));
    let folder = app.opt.reports_dir.join(&id);
    std::fs::create_dir_all(&folder)?;
    let full: Vec<String> = lines.iter().map(|e| format!("{} [{}] {} {}", text(&e["t"]), text(&e["l"]), text(&e["s"]), text(&e["m"]))).collect();
    std::fs::write(folder.join("app.log"), full.join("\n"))?;
    if let Some(s) = &shot {
        std::fs::write(folder.join("screenshot.jpg"), s)?;
    }

    // Từng vùng lỗi được khoanh trên điện thoại: ghi chú, toạ độ theo point và ảnh cắt.
    let (mut regions, mut count) = (Vec::new(), 0);
    for r in body["regions"].as_array().into_iter().flatten().take(50) {
        count += 1;
        let n = |k: &str| r[k].as_f64().unwrap_or(0.0).round() as i64;
        let note = Some(mcp::clean_note(text(&r["note"]), 5000)).filter(|n| !n.is_empty()).unwrap_or(mcp::NO_NOTE.into());
        let place = format!("Vị trí: x {}, y {}, rộng {}, cao {} ({unit})", n("x"), n("y"), n("width"), n("height"));
        regions.extend([format!("## Vùng {count}"), String::new(), note, String::new(), place, String::new()]);
        if let Some(i) = image(&r["image"])? {
            std::fs::write(folder.join(format!("region-{count}.jpg")), i)?;
            regions.extend([format!("![Vùng {count}](region-{count}.jpg)"), String::new()]);
        }
    }
    let crashes = match crash {
        Crash::None => vec![],
        Crash::Process(p) => copy_crashes(&p, &folder),
        Crash::Text(t) => {
            std::fs::write(folder.join("crash.txt"), t)?;
            vec!["crash.txt".to_owned()]
        }
    };
    let mut md = vec![
        format!("# {title}"),
        String::new(),
        format!("- Thời gian: {}", now.format("%H:%M:%S %d/%m/%Y")),
        mcp::NEW_STATUS.into(),
        format!("- Simulator: {}", device),
        format!("- App: {}", name.unwrap_or("không xác định".into())),
        format!("- Log: app.log ({} dòng, 2 phút gần nhất)", lines.len()),
    ];
    md.extend(crashes.iter().map(|c| format!("- Crash: {c}")));
    md.push(String::new());
    if !note.is_empty() || regions.is_empty() {
        md.extend([if note.is_empty() { mcp::NO_NOTE.into() } else { note }, String::new()]);
    }
    md.extend(regions);
    if shot.is_some() {
        md.extend(["## Toàn màn hình".into(), String::new(), "![Ảnh chụp](screenshot.jpg)".into(), String::new()]);
    }
    let md = md.join("\n");
    std::fs::write(folder.join("report.md"), &md)?;
    let tail: Vec<String> = lines.iter().skip(lines.len().saturating_sub(200)).map(|e| format!("{} [{}] {}", text(&e["t"]), text(&e["l"]), text(&e["m"]))).collect();
    Ok(Json(json!({"id": id, "path": folder, "markdown": md, "regions": count, "log": tail.join("\n")})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(slug("Đổi màu lỗi!"), "doi-mau-loi");
        assert_eq!(slug("🎉"), "bug");
        assert_eq!(os_name("com.apple.CoreSimulator.SimRuntime.iOS-27-2"), "iOS 27.2");
        assert!(is_udid("974A4CE0-848D-4119-86AE-BAD7D510A1B8"));
        assert!(!is_udid("974A4CE0-848D-4119-86AE-BAD7D510A1B8x") && !is_udid("--help") && !is_udid(""));
        assert_eq!(predicate(r#"a"b\"#), r#"process == "a\"b\\""#);
    }
    #[test]
    fn log_line() {
        let e = slim(br#"{"eventType":"logEvent","timestamp":"2026-12-26 08:24:47.380123+0700","messageType":"Info","subsystem":"s","eventMessage":"m"}"#);
        assert_eq!(e, Some(json!({"t": "08:24:47.380", "l": "Info", "s": "s", "m": "m"})));
        assert_eq!(slim(b"Filtering the log data"), None);
    }
}
