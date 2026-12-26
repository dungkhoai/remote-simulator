#!/usr/bin/env python3
"""Host cho app Remote Simulator. Chạy trên máy Mac có simulator.

  iPhone (Wi-Fi) --TLS, ghim chứng chỉ--> host.py --> baguette, simctl
  iPhone (4G/5G) --Cloudflare tunnel----> host.py --> baguette, simctl

Mọi request đều phải có token. Host chỉ chạy lệnh con, không mở thêm server nào khác.
"""
import argparse
import asyncio
import base64
import contextlib
import hashlib
import hmac
import json
import os
import plistlib
import re
import secrets
import shutil
import signal
import ssl
import subprocess
import sys
import tarfile
import tempfile
import time
import unicodedata
from collections import deque
from datetime import datetime
from pathlib import Path

import segno
from aiohttp import WSMsgType, web

from . import mcp_server
from .paths import DATA, REPORTS

BAGUETTE_VERSION = "0.6.2"
BAGUETTE_SHA256 = "50739580c162bfd69b58ca3d6b6075aaf2a8df1f355241b87ce9eafd1b730329"
BAGUETTE = DATA / f"baguette-v{BAGUETTE_VERSION}-macOS-arm64" / "Baguette"
UDID = re.compile(r"[0-9A-Fa-f]{8}(-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}")
BUNDLE = re.compile(r"[A-Za-z0-9.-]{1,200}")
PIPE, DEVNULL = asyncio.subprocess.PIPE, asyncio.subprocess.DEVNULL

ap = argparse.ArgumentParser(description="Host cho app Remote Simulator")
ap.add_argument("--port", type=int, default=7443)
ap.add_argument("--no-tunnel", action="store_true", help="chỉ dùng trong Wi-Fi")
ap.add_argument("--public-origin", help="địa chỉ tunnel riêng, trỏ về cổng port+1")
ap.add_argument("--mailbox", default="https://ntfy.sh", help="server ntfy để điện thoại tìm địa chỉ mới, đặt rỗng để tắt")
ap.add_argument("--max-bitrate", type=float, default=8, help="Mbps")
ap.add_argument("--config-dir", type=Path, default=Path.home() / ".config/ios-remote-simulator")
ap.add_argument("--reports-dir", type=Path, default=REPORTS)
ap.add_argument("--reset-token", action="store_true")
ap.add_argument("--device", action="append", default=[], help="simulator bật sẵn khi host chạy")


def say(*a):
    print(*a, flush=True)


# ── Lệnh con ────────────────────────────────────────────────────────
class CommandError(Exception):
    pass


async def run(*cmd, stdin=None, timeout=30, check=True):
    env = {**os.environ, "LANG": "en_US.UTF-8"}  # pbcopy cần UTF-8 để giữ dấu tiếng Việt
    p = await asyncio.create_subprocess_exec(*map(str, cmd), stdin=PIPE if stdin is not None else DEVNULL, stdout=PIPE, stderr=PIPE, env=env)
    try:
        out, err = await asyncio.wait_for(p.communicate(stdin), timeout)
    except asyncio.TimeoutError:
        raise CommandError(f"{Path(str(cmd[0])).name} không trả lời sau {timeout} giây") from None
    finally:
        if p.returncode is None:
            with contextlib.suppress(ProcessLookupError):
                p.kill()
    if check and p.returncode:
        raise CommandError((err or out).decode(errors="replace").strip()[-800:] or f"Lệnh lỗi, mã {p.returncode}")
    return out


def simctl(*a, **k):
    return run("xcrun", "simctl", *a, **k)


def end(p, sig=signal.SIGTERM):
    if p.returncode is None:
        with contextlib.suppress(ProcessLookupError):
            p.send_signal(sig)


async def stop(p, sig=signal.SIGTERM, wait=3):
    if p is None or p.returncode is not None:
        return
    end(p, sig)
    try:
        await asyncio.wait_for(p.wait(), wait)
    except asyncio.TimeoutError:
        with contextlib.suppress(ProcessLookupError):
            p.kill()
        await p.wait()


def install_baguette():
    """Tải đúng bản đã ghim và kiểm tra mã băm trước khi giải nén."""
    if BAGUETTE.exists():
        return
    say(f"Tải Baguette {BAGUETTE_VERSION} (46 MB, chỉ lần đầu)...")
    root = BAGUETTE.parent.parent
    root.mkdir(parents=True, exist_ok=True)
    url = f"https://github.com/tddworks/baguette/releases/download/v{BAGUETTE_VERSION}/baguette_v{BAGUETTE_VERSION}_macOS_arm64.tar.gz"
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        archive = Path(tmp) / "b.tgz"
        if subprocess.run(["curl", "-fL", "--progress-bar", "--retry", "3", "-o", archive, url]).returncode:
            sys.exit("Không tải được Baguette, kiểm tra mạng rồi chạy lại.")
        if hashlib.sha256(archive.read_bytes()).hexdigest() != BAGUETTE_SHA256:
            sys.exit("Tệp Baguette tải về không khớp mã băm, dừng lại.")
        subprocess.run(["tar", "-xzf", archive, "-C", tmp], check=True)
        os.replace(Path(tmp) / BAGUETTE.parent.name, BAGUETTE.parent)


# ── Một tiến trình `baguette input`: mỗi dòng JSON vào, một dòng trả lời ra ──
class Line:
    def __init__(self, udid, touch=False):
        self.udid, self.touch, self.proc, self.waiting, self.lock = udid, touch, None, deque(), asyncio.Lock()

    async def _ensure(self):
        async with self.lock:
            if self.proc and self.proc.returncode is None:
                return
            proc = await asyncio.create_subprocess_exec(
                str(BAGUETTE), "input", "--udid", self.udid, stdin=PIPE, stdout=PIPE, stderr=DEVNULL, limit=32 * 1024 * 1024)
            waiting = deque()
            asyncio.create_task(self._read(proc, waiting))
            if self.touch:
                # Cú chạm đầu của mỗi tiến trình mới hay bị mất. Nhấc một ngón không tồn tại để làm nóng trước.
                ready = asyncio.get_running_loop().create_future()
                waiting.append(ready)
                proc.stdin.write(b'{"type":"touch1-up","x":1,"y":1,"width":402,"height":874}\n')
                with contextlib.suppress(asyncio.TimeoutError):
                    await asyncio.wait_for(ready, 5)
                await asyncio.sleep(0.3)
            self.proc, self.waiting = proc, waiting

    async def _read(self, proc, waiting):
        with contextlib.suppress(Exception):
            while line := await proc.stdout.readline():
                if waiting:
                    f = waiting.popleft()
                    if not f.done():
                        f.set_result(line)
        await stop(proc)
        for f in waiting:
            if not f.done():
                f.set_result(b'{"ok":false,"error":"Ket noi toi simulator bi ngat"}')

    async def post(self, msg):
        """Gửi ngay, trả về future của câu trả lời. Thứ tự gửi được giữ nguyên."""
        await self._ensure()
        f = asyncio.get_running_loop().create_future()
        self.waiting.append(f)
        try:
            self.proc.stdin.write(json.dumps(msg).encode() + b"\n")
        except (OSError, RuntimeError):
            f.set_result(b'{"ok":false,"error":"Ket noi toi simulator bi ngat"}')
        return f

    async def ask(self, msg, timeout=15):
        try:
            return json.loads(await asyncio.wait_for(await self.post(msg), timeout))
        except asyncio.TimeoutError:
            await self.close()  # câu trả lời đến muộn sẽ lệch hàng, nên bỏ cả tiến trình
            raise CommandError("Simulator không trả lời") from None

    async def close(self):
        await stop(self.proc)


# ── Một simulator ───────────────────────────────────────────────────
BLOCKED = "Device Hub của Xcode đang chiếm máy ảo này."
EDGES = {1: "left", 2: "top", 3: "bottom", 4: "right"}
KEYS = {0x28: "Enter", 0x29: "Escape", 0x2A: "Backspace", 0x2B: "Tab", 0x2C: "Space", 0x4F: "ArrowRight", 0x50: "ArrowLeft", 0x51: "ArrowDown", 0x52: "ArrowUp"}
KEYS |= {0x04 + i: f"Key{chr(65 + i)}" for i in range(26)}
MODIFIERS = {0xE0: "control", 0xE1: "shift", 0xE2: "option", 0xE3: "command", 0xE4: "control", 0xE5: "shift", 0xE6: "option", 0xE7: "command"}


class Device:
    all = {}

    def __init__(self, udid):
        self.udid = udid
        self.hand = Line(udid, touch=True)  # cảm ứng, phím, nút
        self.eye = Line(udid)   # hỏi app đang mở và hướng màn hình; tách riêng để không làm chậm cảm ứng
        self.width, self.height, self.pixels, self.orientation = 402, 874, None, "portrait"
        self.pid, self.seen, self.blocked = None, 0.0, False
        self.look_lock = asyncio.Lock()
        self.viewers, self.poller, self.recording = set(), None, None

    @classmethod
    def of(cls, udid):
        if not UDID.fullmatch(udid or ""):
            raise web.HTTPBadRequest(text="Thiếu hoặc sai mã simulator")
        return cls.all.setdefault(udid.upper(), cls(udid.upper()))

    async def look(self, max_age=0.0):
        """Cập nhật app đang mở, cỡ và hướng màn hình."""
        async with self.look_lock:
            if time.monotonic() - self.seen < max_age:
                return
            r = await self.eye.ask({"type": "describe_ui", "x": self.width / 2, "y": self.height / 2})
            tree = r.get("tree") or {}
            screen = tree.get("screen") or {}
            if not screen:
                raise CommandError("Chưa xác định được app đang mở")
            # nodeId = ax1:<udid>:<pid>:...
            part = (tree.get("nodeId") or "").split(":")
            self.pid = int(part[2]) if len(part) > 2 and part[2].isdigit() else None
            self.width, self.height = screen["width"], screen["height"]
            px = (screen.get("target") or {}).get("pixelSize") or {}
            self.pixels = (px["width"], px["height"]) if px else None
            self.orientation = screen.get("orientation", "portrait").replace("-", "_")
            self.seen = time.monotonic()

    async def foreground(self, max_age=1.0):
        await self.look(max_age)
        if not self.pid:
            raise CommandError("Chưa xác định được app đang mở")
        path = (await run("ps", "-o", "comm=", "-p", self.pid, check=False)).decode().strip()
        if not path:
            raise CommandError("App vừa đóng")
        bundle = None
        with contextlib.suppress(OSError, plistlib.InvalidFileException):
            bundle = plistlib.loads((Path(path).parent / "Info.plist").read_bytes()).get("CFBundleIdentifier")
        return {"pid": self.pid, "bundleId": bundle, "process": Path(path).name}

    async def check_blocked(self):
        """Device Hub gắn vào thì nút Home, khoá... không ăn, còn cảm ứng tuỳ lúc."""
        out = await simctl("spawn", self.udid, "notifyutil", "-g", "com.apple.coredevice.dtuhidd.active", check=False)
        self.blocked = out.split()[-1:] == [b"1"]

    # Người đang điều khiển: báo cỡ và hướng màn hình khi thay đổi.
    async def join(self, ws):
        self.viewers.add(ws)
        await self.tell(ws)
        if not self.poller:
            self.poller = asyncio.create_task(self._poll())

    async def leave(self, ws):
        self.viewers.discard(ws)
        if not self.viewers and self.poller:
            self.poller.cancel()
            self.poller = None

    async def tell(self, *to):
        if not self.pixels:
            return
        body = b"\x82" + json.dumps({"width": self.pixels[0], "height": self.pixels[1], "orientation": self.orientation}).encode()
        for ws in to or list(self.viewers):
            with contextlib.suppress(Exception):
                await ws.send_bytes(body)

    async def refresh(self, max_age=0.0):
        before = (self.pixels, self.orientation)
        with contextlib.suppress(CommandError):
            await self.look(max_age)
        if (self.pixels, self.orientation) != before:
            await self.tell()

    async def _poll(self):
        while True:
            await self.refresh(2)
            await asyncio.sleep(2)

    async def close(self):
        if self.poller:
            self.poller.cancel()
            self.poller = None
        if self.recording:
            await stop(self.recording[0], signal.SIGINT)
            shutil.rmtree(self.recording[1].parent, ignore_errors=True)
            self.recording = None
        await asyncio.gather(self.hand.close(), self.eye.close())


# ── Hình ────────────────────────────────────────────────────────────
KEEPALIVE = b"\x00\x00\x00\x01\x00"  # gói rỗng: màn hình tĩnh không sinh khung, app cần biết kết nối còn sống
QUEUE_LIMIT = 12


def jpeg_size(b):
    i = 2
    while i + 9 < len(b) and b[i] == 0xFF:
        if 0xC0 <= b[i + 1] <= 0xC3:
            return int.from_bytes(b[i + 7:i + 9], "big"), int.from_bytes(b[i + 5:i + 7], "big")
        i += 2 + int.from_bytes(b[i + 2:i + 4], "big")
    return None


async def video(request):
    dev = Device.of(request.match_info["udid"])
    ws = web.WebSocketResponse(compress=False)
    await ws.prepare(request)
    top = int(request.app["opt"].max_bitrate * 1_000_000)
    proc = await asyncio.create_subprocess_exec(str(BAGUETTE), "stream", "--udid", dev.udid, "--format", "avcc", "--fps", "60",
                                                "--bitrate", str(top), stdin=PIPE, stdout=PIPE, stderr=DEVNULL, limit=8 * 1024 * 1024)
    queue, ready = deque(), asyncio.Event()

    def tell(**m):
        with contextlib.suppress(OSError, RuntimeError):
            proc.stdin.write(json.dumps(m).encode() + b"\n")

    async def pump():
        rate, skipping, calm = top, False, time.monotonic()
        while True:
            head = await proc.stdout.readexactly(4)
            body = await proc.stdout.readexactly(int.from_bytes(head, "big"))
            tag = body[0]
            if tag == 3:
                # Mạng chậm: bỏ khung cho tới khung khoá kế tiếp và giảm bitrate, thay vì để trễ dồn lại.
                if not skipping and len(queue) >= QUEUE_LIMIT:
                    skipping, calm = True, time.monotonic()
                    rate = max(rate // 2, 1_000_000)
                    tell(cmd="set_bitrate", bps=rate)
                    tell(cmd="force_idr")
                if skipping:
                    continue
                if rate < top and time.monotonic() - calm > 10:
                    rate, calm = min(rate * 5 // 4, top), time.monotonic()
                    tell(cmd="set_bitrate", bps=rate)
            elif tag == 2:
                skipping = False
            elif tag == 4 and not dev.pixels and (size := jpeg_size(body[1:])):
                # Biết cỡ màn hình ngay từ ảnh đầu, không chờ look() vốn có thể mất vài giây.
                dev.pixels, dev.width, dev.height = size, size[0] / 3, size[1] / 3
                await dev.tell()
            queue.append(head + body)
            ready.set()

    async def send():
        while True:
            try:
                await asyncio.wait_for(ready.wait(), 2)
            except asyncio.TimeoutError:
                await ws.send_bytes(KEEPALIVE)
                continue
            while queue:
                await ws.send_bytes(queue.popleft())
            ready.clear()

    async def listen():
        async for _ in ws:
            pass

    tasks = [asyncio.create_task(t()) for t in (pump, send, listen)]
    try:
        await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
    finally:
        end(proc)  # trước mọi await: handler có thể bị huỷ ngay trong lúc dọn dẹp
        for t in tasks:
            t.cancel()
        await asyncio.gather(*tasks, return_exceptions=True)
        await stop(proc)
        await ws.close()
    return ws


# ── Điều khiển: [tag][JSON] ─────────────────────────────────────────
async def control(request):
    dev = Device.of(request.match_info["udid"])
    ws = web.WebSocketResponse(compress=False, max_msg_size=64 * 1024)
    await ws.prepare(request)
    held = set()      # phím bổ trợ đang giữ
    finger = None     # chạm dở dang, để nhả nếu mất kết nối giữa chừng
    jobs = set()

    def background(coro):
        t = asyncio.create_task(coro)
        jobs.add(t)
        t.add_done_callback(jobs.discard)

    async def acknowledge(ack, future):
        r = json.loads(await future) if future else {"ok": True}
        out = {"ack": ack, "ok": bool(r.get("ok")) and not dev.blocked}
        if not out["ok"]:
            out["error"] = BLOCKED if dev.blocked else r.get("error", "Lỗi điều khiển")
        with contextlib.suppress(Exception):
            await ws.send_bytes(b"\x84" + json.dumps(out).encode())

    async def rotate(value):
        try:
            await run(BAGUETTE, "orientation", "--udid", dev.udid, value)
        except CommandError as e:
            say("Xoay lỗi:", e)
        for wait in (0.3, 0.7):  # app xoay có hiệu ứng, xem lại hai lần
            await asyncio.sleep(wait)
            await dev.refresh()

    async def handle(tag, b):
        nonlocal finger
        size = {"width": dev.width, "height": dev.height}
        if tag == 3:
            kind = {"begin": "down", "move": "move", "end": "up"}[b["type"]]
            if kind == "move" and len(dev.hand.waiting) > 30:
                return None
            m = {"type": f"touch1-{kind}", "x": float(b["x"]) * dev.width, "y": float(b["y"]) * dev.height, **size}
            if b.get("edge") in EDGES:
                m["edge"] = EDGES[b["edge"]]
            finger = None if kind == "up" else {**m, "type": "touch1-up"}
            return await dev.hand.post(m)
        if tag == 5:
            kind = {"begin": "down", "move": "move", "end": "up"}[b["type"]]
            if kind == "move" and len(dev.hand.waiting) > 30:
                return None
            m = {"type": f"touch2-{kind}", "x1": float(b["x1"]) * dev.width, "y1": float(b["y1"]) * dev.height,
                 "x2": float(b["x2"]) * dev.width, "y2": float(b["y2"]) * dev.height, **size}
            finger = None if kind == "up" else {**m, "type": "touch2-up"}
            return await dev.hand.post(m)
        if tag == 4:
            name = {"home": "home", "app_switcher": "app-switcher", "lock": "lock"}[b["button"]]
            return await dev.hand.post({"type": "button", "button": name})
        if tag == 6:
            usage = int(b["usage"])
            if usage in MODIFIERS:
                (held.add if b["type"] == "down" else held.discard)(MODIFIERS[usage])
            elif b["type"] == "down" and usage in KEYS:
                return await dev.hand.post({"type": "key", "code": KEYS[usage], "modifiers": sorted(held)})
            return None
        if tag == 7:
            value = b["orientation"].replace("_", "-")
            if value in ("portrait", "landscape-left", "landscape-right", "portrait-upside-down"):
                background(rotate(value))
            return None
        if tag == 0x0C:
            return await dev.hand.post({"type": "button", "button": "software-keyboard"})
        return None

    try:
        await dev.hand._ensure()  # khởi động sẵn, để cú chạm đầu không phải chờ
        background(dev.check_blocked())
        await dev.join(ws)
        async for m in ws:
            if m.type != WSMsgType.BINARY or not m.data:
                continue
            try:
                body = json.loads(m.data[1:] or b"{}")
                future = await handle(m.data[0], body)
            except (KeyError, ValueError, TypeError, AttributeError):
                continue  # gói sai định dạng
            if "ack" in body:
                background(acknowledge(body["ack"], future))
    finally:
        await dev.leave(ws)
        if finger:
            with contextlib.suppress(Exception):
                await dev.hand.post(finger)
        for t in list(jobs):
            t.cancel()
    return ws


# ── Log ─────────────────────────────────────────────────────────────
def predicate(process):
    return 'process == "%s"' % re.sub(r'([\\"])', r"\\\1", process)


def slim(line):
    try:
        e = json.loads(line)
    except ValueError:
        return None
    if not isinstance(e, dict) or e.get("eventType") != "logEvent":
        return None
    return {"t": (e.get("timestamp") or "")[11:23], "l": e.get("messageType") or "Default", "s": e.get("subsystem") or "", "m": (e.get("eventMessage") or "")[:4000]}


async def logs(request):
    dev = Device.of(request.query.get("device"))
    ws = web.WebSocketResponse(compress=False)
    await ws.prepare(request)
    try:
        app = await dev.foreground(0)
    except CommandError as e:
        await ws.send_json({"error": str(e)})
        await ws.close()
        return ws
    await ws.send_json({"app": app["bundleId"] or app["process"]})
    proc = await asyncio.create_subprocess_exec("xcrun", "simctl", "spawn", dev.udid, "log", "stream", "--style", "ndjson", "--level", "debug",
                                                "--predicate", predicate(app["process"]), stdout=PIPE, stderr=DEVNULL, limit=4 * 1024 * 1024)
    queue = asyncio.Queue(2000)

    async def pump():
        while line := await proc.stdout.readline():
            if (e := slim(line)) and not queue.full():  # mạng chậm thì bỏ bớt
                queue.put_nowait(e)

    async def send():
        while True:
            await ws.send_json(await queue.get())

    async def listen():
        async for _ in ws:
            pass

    tasks = [asyncio.create_task(t()) for t in (pump, send, listen)]
    try:
        await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
    finally:
        end(proc)  # trước mọi await: handler có thể bị huỷ ngay trong lúc dọn dẹp
        for t in tasks:
            t.cancel()
        await asyncio.gather(*tasks, return_exceptions=True)
        await stop(proc)
        await ws.close()
    return ws


# ── Báo cáo bug ─────────────────────────────────────────────────────
async def bug(request):
    dev = Device.of(request.query.get("device"))
    body = await read_json(request)
    title = str(body.get("title") or "").strip()[:120] or "Bug chưa đặt tên"
    note = str(body.get("note") or "")[:20_000]
    shot = body.get("screenshot")
    app = None
    with contextlib.suppress(CommandError):
        app = await dev.foreground(0)

    async def version():
        if not app or not app["bundleId"]:
            return ""
        info = (await simctl("appinfo", dev.udid, app["bundleId"], check=False)).decode(errors="replace")
        get = lambda k: (m := re.search(k + r'\s*=\s*"?([^";\n]+)', info)) and m[1].strip()
        short, build = get("CFBundleShortVersionString"), get("CFBundleVersion")
        return " ".join(filter(None, [short, build and f"({build})"]))

    async def recent_log():
        if not app:
            return []
        try:
            out = await simctl("spawn", dev.udid, "log", "show", "--last", "2m", "--style", "ndjson", "--info", "--debug", "--predicate", predicate(app["process"]), check=False)
        except CommandError:
            return []
        return [e for e in map(slim, out.splitlines()) if e]

    devices, ver, lines = await asyncio.gather(simulators(), version(), recent_log())
    device = next((f'{d["name"]}, {os_name(d["runtime"])}' for d in devices if d["device"] == dev.udid), dev.udid)
    plain = "".join(c for c in unicodedata.normalize("NFD", title.replace("đ", "d").replace("Đ", "D")) if not unicodedata.combining(c))
    now = datetime.now()
    slug = re.sub(r"[^a-z0-9]+", "-", plain.lower()).strip("-")[:40].strip("-") or "bug"
    folder = request.app["opt"].reports_dir / f"{now:%Y-%m-%d-%H-%M-%S}-{slug}"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "app.log").write_text("\n".join(f'{e["t"]} [{e["l"]}] {e["s"]} {e["m"]}' for e in lines))
    if isinstance(shot, str):
        (folder / "screenshot.jpg").write_bytes(base64.b64decode(shot))
    # Từng vùng lỗi được khoanh trên điện thoại: ghi chú, toạ độ theo point và ảnh cắt.
    regions, count = [], 0
    for r in (body.get("regions") or [])[:50]:
        count += 1
        x, y, w, h = (round(float(r.get(k) or 0)) for k in ("x", "y", "width", "height"))
        regions += [f"## Vùng {count}", "", str(r.get("note") or "").strip()[:5000] or "_Không có ghi chú._", "", f"Vị trí: x {x}, y {y}, rộng {w}, cao {h} (pt)", ""]
        if isinstance(r.get("image"), str):
            (folder / f"region-{count}.jpg").write_bytes(base64.b64decode(r["image"]))
            regions += [f"![Vùng {count}](region-{count}.jpg)", ""]
    crashes = []  # crash của app trong 15 phút gần nhất
    if app:
        for f in (Path.home() / "Library/Logs/DiagnosticReports").glob("*.ips"):
            if f.name.startswith(app["process"] + "-") and time.time() - f.stat().st_mtime < 900:
                shutil.copy(f, folder / f.name)
                crashes.append(f.name)
    name = f'{app["bundleId"] or app["process"]} {ver}'.strip() if app else "không xác định"
    md = [f"# {title}", "", f"- Thời gian: {now:%H:%M:%S %d/%m/%Y}", f"- Simulator: {device}", f"- App: {name}",
          f"- Log: app.log ({len(lines)} dòng, 2 phút gần nhất)", *(f"- Crash: {c}" for c in crashes), ""]
    if note or not regions:
        md += [note or "_Không có ghi chú._", ""]
    md += regions
    if shot:
        md += ["## Toàn màn hình", "", "![Ảnh chụp](screenshot.jpg)", ""]
    text = "\n".join(md)
    (folder / "report.md").write_text(text)
    return web.json_response({"id": folder.name, "path": str(folder), "markdown": text, "regions": count,
                              "log": "\n".join(f'{e["t"]} [{e["l"]}] {e["m"]}' for e in lines[-200:])})


# ── Các đường dẫn HTTP ──────────────────────────────────────────────
OK = {"ok": True}


async def read_json(request):
    try:
        body = json.loads(await request.read() or b"{}")
    except ValueError:
        body = None
    if not isinstance(body, dict):
        raise web.HTTPBadRequest(text="JSON không hợp lệ")
    return body


def os_name(runtime):
    p = runtime.rsplit(".", 1)[-1].split("-")
    return f"{p[0]} {'.'.join(p[1:3])}"


async def simulators():
    data = json.loads(await simctl("list", "devices", "available", "-j"))["devices"]
    found = [{"device": d["udid"], "name": d["name"], "runtime": rt, "state": d["state"]} for rt, ds in data.items() if ".iOS-" in rt for d in ds
             if "iPhone-Duo" not in d.get("deviceTypeIdentifier", "")]  # không dùng máy gập
    return sorted(found, key=lambda d: d["state"] != "Booted")


async def grid(request):
    return web.json_response({"devices": await simulators()})


async def state_of(udid):
    return next((d["state"] for d in await simulators() if d["device"] == udid), None)


async def boot(udid):
    state = await state_of(udid)
    if state is None:
        raise web.HTTPNotFound(text="Không có simulator này")
    if state != "Booted":
        await run(BAGUETTE, "boot", "--udid", udid, timeout=110)


async def start(request):
    await boot(Device.of((await read_json(request)).get("udid")).udid)
    return web.json_response(OK)


async def shut(request):
    dev = Device.of((await read_json(request)).get("udid"))
    await dev.close()
    if await state_of(dev.udid) == "Booted":
        await simctl("shutdown", dev.udid, timeout=60)
    return web.json_response(OK)


async def info(request):
    return web.json_response({"name": request.app["name"], "publicURL": request.app["public"]["url"], "mailbox": request.app["mailbox"]})


async def screenshot(request):
    dev = Device.of(request.match_info["udid"])
    with tempfile.TemporaryDirectory() as tmp:
        f = Path(tmp) / "s.jpg"
        # Ảnh thô theo chiều dọc như luồng hình; app tự xoay. (simctl thì đã xoay sẵn.)
        await run(BAGUETTE, "screenshot", "--udid", dev.udid, "--quality", "0.92", "--output", f)
        return web.Response(body=f.read_bytes(), content_type="image/jpeg")


async def record_start(request):
    dev = Device.of(request.match_info["udid"])
    if dev.recording and dev.recording[0].returncode is None:
        raise web.HTTPConflict(text="Đang quay rồi")
    f = Path(tempfile.mkdtemp(prefix="remote-sim-")) / "video.mp4"
    p = await asyncio.create_subprocess_exec(str(BAGUETTE), "record", "--udid", dev.udid, "--output", str(f), stdout=DEVNULL, stderr=DEVNULL)
    dev.recording = (p, f)
    with contextlib.suppress(asyncio.TimeoutError):
        await asyncio.wait_for(p.wait(), 1)
        dev.recording = None
        shutil.rmtree(f.parent, ignore_errors=True)
        raise CommandError("Không quay được màn hình")
    return web.json_response(OK)


async def record_stop(request):
    dev = Device.of(request.match_info["udid"])
    if not dev.recording:
        raise web.HTTPConflict(text="Chưa quay")
    (p, f), dev.recording = dev.recording, None
    try:
        await stop(p, signal.SIGINT, 20)
        if not f.exists() or not f.stat().st_size:
            raise CommandError("Không lưu được video")
        res = web.StreamResponse(headers={"Content-Type": "video/mp4", "Content-Length": str(f.stat().st_size)})
        await res.prepare(request)
        with f.open("rb") as src:
            while chunk := src.read(256 * 1024):
                await res.write(chunk)
        await res.write_eof()
        return res
    finally:
        shutil.rmtree(f.parent, ignore_errors=True)


async def pasteboard(request):
    dev = Device.of(request.query.get("device"))
    # Không dùng `simctl pbcopy`: khi Device Hub đang mở, nó báo thành công mà không ghi gì.
    r = await dev.hand.ask({"type": "paste", "text": str((await read_json(request)).get("text") or ""), "press": False})
    if not r.get("ok"):
        raise CommandError(r.get("error") or "Không ghi được bảng nhớ của máy ảo")
    return web.json_response(OK)


async def type_text(request):
    """Nhập cả đoạn chữ vào ô đang chọn trên máy ảo."""
    dev = Device.of(request.query.get("device"))
    text = str((await read_json(request)).get("text") or "")
    await dev.check_blocked()
    if not dev.blocked:
        # Dán thì nhập được cả tiếng Việt và emoji.
        msg = {"type": "paste", "text": text, "press": True}
    elif text.isascii():
        # Device Hub chiếm máy thì tổ hợp Cmd+V bị mất, phím thường vẫn vào.
        msg = {"type": "type", "text": text}
    else:
        raise CommandError("Device Hub đang mở, chỉ gửi được chữ không dấu.")
    r = await dev.hand.ask(msg, timeout=15 + len(text) / 10)
    if not r.get("ok"):
        raise CommandError(r.get("error") or "Không gửi được chữ")
    return web.json_response(OK)


KEYBOARD = ("com.apple.keyboard.preferences", "AutomaticMinimizationEnabled")


async def keyboard_shown(dev):
    """iOS tự thu bàn phím ảo khi thấy có bàn phím cứng (máy ảo luôn có). Giá trị 0 là không thu, tức bàn phím hiện."""
    return (await simctl("spawn", dev.udid, "defaults", "read", *KEYBOARD, check=False)).strip() == b"0"


async def keyboard(request):
    dev = Device.of(request.query.get("device"))
    if request.method == "POST":
        on = (await read_json(request)).get("on")
        if not isinstance(on, bool):
            raise web.HTTPBadRequest(text="Thiếu giá trị on")
        if await keyboard_shown(dev) != on:
            # Nút này đổi ngay trên ô đang chọn; không có ô nào đang chọn thì có thể không ăn, khi đó ghi thẳng thiết lập.
            await dev.hand.ask({"type": "button", "button": "software-keyboard"})
            await asyncio.sleep(0.5)
            if await keyboard_shown(dev) != on:
                await simctl("spawn", dev.udid, "defaults", "write", *KEYBOARD, "-bool", "NO" if on else "YES")
    return web.json_response({"on": await keyboard_shown(dev)})


async def openurl(request):
    dev = Device.of(request.query.get("device"))
    url = str((await read_json(request)).get("url") or "")
    if not re.match(r"[A-Za-z][A-Za-z0-9+.-]*:", url):
        raise web.HTTPBadRequest(text="Liên kết không hợp lệ")
    await simctl("openurl", dev.udid, url)
    return web.json_response(OK)


async def stats(request):
    app = await Device.of(request.query.get("device")).foreground()
    out = (await run("ps", "-o", "%cpu=,rss=", "-p", app["pid"])).decode().replace(",", ".").split()
    return web.json_response({"bundleId": app["bundleId"], "cpu": float(out[0]), "memoryMB": round(int(out[1]) / 1024)})


async def apps(request):
    dev = Device.of(request.query.get("device"))
    raw = await simctl("listapps", dev.udid)
    found = json.loads(await run("plutil", "-convert", "json", "-o", "-", "-", stdin=raw))
    out = [{"bundleId": a["CFBundleIdentifier"], "name": a.get("CFBundleDisplayName") or a.get("CFBundleName") or a["CFBundleIdentifier"]}
           for a in found.values() if a.get("ApplicationType") == "User"]
    return web.json_response({"apps": sorted(out, key=lambda a: a["name"].lower())})


async def launch(request):
    dev = Device.of(request.query.get("device"))
    bundle = (await read_json(request)).get("bundleId")
    if not isinstance(bundle, str) or not BUNDLE.fullmatch(bundle):
        raise web.HTTPBadRequest(text="Bundle ID không hợp lệ")
    await simctl("launch", "--terminate-running-process", dev.udid, bundle)
    return web.json_response(OK)


async def repair(request):
    dev = Device.of(request.query.get("device"))
    await run(BAGUETTE, "heal", "--udid", dev.udid, timeout=90)
    await asyncio.gather(dev.hand.close(), dev.eye.close())  # nối lại với dịch vụ cảm ứng mới
    await dev.check_blocked()
    return web.json_response(OK)


async def mcp(request):
    """MCP kiểu Streamable HTTP, mỗi yêu cầu một câu trả lời JSON."""
    try:
        msg = json.loads(await request.read())
    except ValueError:
        msg = None
    reply = await asyncio.to_thread(mcp_server.respond, msg)
    return web.json_response(reply) if reply else web.Response(status=202)


@web.middleware
async def guard(request, handler):
    m = re.fullmatch(r"Bearer\s+(\S+)", request.headers.get("Authorization", ""), re.I)
    if not m or not hmac.compare_digest(hashlib.sha256(m[1].encode()).digest(), request.app["token_hash"]):
        return web.json_response({"error": "Sai hoặc thiếu token"}, status=401)
    try:
        return await handler(request)
    except web.HTTPException as e:
        return web.json_response({"error": e.text}, status=e.status)
    except CommandError as e:
        return web.json_response({"error": str(e)}, status=503)
    except (ConnectionError, asyncio.CancelledError):
        raise
    except Exception as e:
        say(f"Lỗi ở {request.path}: {type(e).__name__}: {e}")
        return web.json_response({"error": f"Lỗi trên máy Mac: {type(e).__name__}"}, status=500)


# ── Khởi động ───────────────────────────────────────────────────────
def prepare(opt):
    d = opt.config_dir
    d.mkdir(parents=True, exist_ok=True, mode=0o700)

    def write_private(path, text):
        with os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
            f.write(text)
        path.chmod(0o600)

    token, cert, key = d / "token", d / "cert.pem", d / "key.pem"
    if opt.reset_token or not token.exists():
        write_private(token, secrets.token_urlsafe(32))
    if not cert.exists() or not key.exists():
        subprocess.run(["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-sha256", "-days", "3650",
                        "-subj", "/CN=Remote Simulator", "-keyout", key, "-out", cert], check=True, capture_output=True)
    key.chmod(0o600)
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.load_cert_chain(cert, key)
    fingerprint = hashlib.sha256(ssl.PEM_cert_to_DER_cert(cert.read_text())).hexdigest()
    return token.read_text().strip(), tls, fingerprint, write_private


def mailbox_letter(token, url, now):
    """Hộp thư là một topic ntfy có tên suy ra từ token nên người ngoài không đoán được.

    Thư có chữ ký: app sẽ gửi token tới địa chỉ trong thư, nên phải chắc thư do đúng máy Mac này viết.
    """
    sign = lambda s: hmac.new(token.encode(), s.encode(), hashlib.sha256).hexdigest()
    body = base64.urlsafe_b64encode(json.dumps({"u": url, "t": int(now)}).encode()).decode().rstrip("=")
    return "rs-" + sign("topic")[:40], f"{body}.{sign('address.' + body)}"


async def announce(base, token, public):
    sent, at, warned = None, 0.0, False
    while True:
        url = public["url"]
        # ntfy giữ thư 12 giờ nên gửi lại mỗi 6 giờ, kể cả khi địa chỉ không đổi.
        if url and (url != sent or time.time() - at > 6 * 3600):
            topic, letter = mailbox_letter(token, url, time.time())
            try:
                await run("curl", "-fsS", "-m", "15", "-H", "Firebase: no", "--data-binary", "@-", f"{base}/{topic}", stdin=letter.encode(), timeout=20)
                sent, at, warned = url, time.time(), False
            except CommandError as e:
                if not warned:
                    say("Chưa gửi được địa chỉ mới lên hộp thư, sẽ thử lại:", e)
                warned = True
                await asyncio.sleep(25)
        await asyncio.sleep(5)


async def tunnel(port, public, first):
    while True:
        try:
            p = await asyncio.create_subprocess_exec("cloudflared", "tunnel", "--no-autoupdate", "--url", f"http://127.0.0.1:{port}", stdout=DEVNULL, stderr=PIPE)
        except FileNotFoundError:
            say("Chưa có cloudflared nên chỉ dùng được Wi-Fi. Cài bằng: brew install cloudflared")
            first.set()
            return
        try:
            while line := await p.stderr.readline():
                if m := re.search(rb"https://(?!api\.)[a-z0-9-]+\.trycloudflare\.com", line):
                    public["url"] = m[0].decode()
                    first.set()
        finally:
            public["url"] = None
            await stop(p)
        say("Tunnel bị ngắt, thử lại sau 5 giây...")
        await asyncio.sleep(5)


async def main():
    opt = ap.parse_args()
    install_baguette()
    token, tls, fingerprint, write_private = prepare(opt)
    name = (await run("scutil", "--get", "LocalHostName")).decode().strip()
    public = {"url": opt.public_origin}
    # Địa chỉ riêng thì cố định, không cần hộp thư.
    mailbox = opt.mailbox.rstrip("/") if opt.mailbox.startswith("https://") and not opt.no_tunnel and not opt.public_origin else None

    app = web.Application(middlewares=[guard], client_max_size=48 * 1024 * 1024)
    app["opt"], app["name"], app["public"], app["token_hash"] = opt, name, public, hashlib.sha256(token.encode()).digest()
    app.add_routes([
        web.get("/rs/info", info), web.get("/rs/stats", stats), web.get("/rs/apps", apps), web.get("/rs/logs", logs),
        web.post("/rs/launch", launch), web.post("/rs/bug", bug), web.post("/rs/repair", repair),
        web.get("/rs/keyboard", keyboard), web.post("/rs/keyboard", keyboard),
        web.get("/grid/api", grid), web.post("/grid/api/start", start), web.post("/grid/api/shutdown", shut),
        web.post("/mcp", mcp), web.post("/pasteboard", pasteboard), web.post("/rs/type", type_text), web.post("/openurl", openurl),
        web.get("/helper/{udid}/stream.avcc", video), web.get("/helper/{udid}/ws", control), web.get("/helper/{udid}/screenshot", screenshot),
        web.post("/helper/{udid}/recording/start", record_start), web.post("/helper/{udid}/recording/stop", record_stop),
    ])
    app["mailbox"] = mailbox
    mcp_server.REPORTS = opt.reports_dir
    done = asyncio.Event()
    for s in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        asyncio.get_running_loop().add_signal_handler(s, done.set)

    runner = web.AppRunner(app, access_log=None, shutdown_timeout=1)
    await runner.setup()
    try:
        await web.TCPSite(runner, "0.0.0.0", opt.port, ssl_context=tls).start()
        await web.TCPSite(runner, "127.0.0.1", opt.port + 1).start()  # chỉ cho tunnel
    except OSError:
        await runner.cleanup()
        sys.exit(f"Cổng {opt.port} hoặc {opt.port + 1} đang bận. Host cũ còn chạy thì tắt nó trước.")
    awake = subprocess.Popen(["caffeinate", "-i", "-w", str(os.getpid())])  # Mac không ngủ khi host đang chạy

    link_task = post_task = None
    if not opt.no_tunnel and not public["url"]:
        first = asyncio.Event()
        link_task = asyncio.create_task(tunnel(opt.port + 1, public, first))
        with contextlib.suppress(asyncio.TimeoutError):
            await asyncio.wait_for(first.wait(), 20)
        if mailbox:
            post_task = asyncio.create_task(announce(mailbox, token, public))
    for udid in opt.device:
        try:
            await boot(Device.of(udid).udid)
        except (CommandError, web.HTTPException) as e:
            say(f"Không bật được {udid}: {getattr(e, 'text', None) or e}")

    found = re.findall(r"inet (\d+\.\d+\.\d+\.\d+)", (await run("ifconfig")).decode())
    ips = [ip for ip in found if not ip.startswith(("127.", "169.254."))][:2]
    lan = [f"https://{h}:{opt.port}" for h in [f"{name}.local", *ips]]
    payload = json.dumps({"n": name, "t": token, "f": fingerprint, "l": lan, "p": public["url"], "m": mailbox}).encode()
    link = "remotesim://pair?d=" + base64.urlsafe_b64encode(payload).decode().rstrip("=")
    write_private(opt.config_dir / "pairing-link", link)
    segno.make(link, error="l").terminal(compact=True)
    say(f"""
Mở app Remote Simulator trên iPhone và quét mã trên.
  Wi-Fi:     {'  '.join(lan)}
  Từ xa:     {public['url'] or 'tắt'}
  Báo bug:   {opt.reports_dir}
Mã này cho toàn quyền điều khiển simulator, đừng chia sẻ. Ctrl+C để dừng.""")
    await done.wait()

    tasks = [t for t in (link_task, post_task) if t]
    for t in tasks:
        t.cancel()
    await asyncio.gather(*tasks, return_exceptions=True)
    await asyncio.gather(*(d.close() for d in Device.all.values()), return_exceptions=True)
    await runner.cleanup()
    awake.terminate()

