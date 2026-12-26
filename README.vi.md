<div align="center">

<img src="docs/logo.png" width="112" alt="Biểu tượng Remote Simulator">

# Remote Simulator

**Test app trong máy ảo ngay trên chiếc điện thoại bạn đang cầm.**

Điều khiển iOS Simulator và máy ảo Android trên máy tính bằng iPhone hoặc điện thoại Android,<br>và khoanh bug ngay tại chỗ nhìn thấy.

[![Phiên bản](https://img.shields.io/github/v/release/dungkhoai/remote-simulator?label=release&color=0b5cd6)](https://github.com/dungkhoai/remote-simulator/releases/latest)
[![Giấy phép](https://img.shields.io/github/license/dungkhoai/remote-simulator?color=0b5cd6)](LICENSE)
![Server](https://img.shields.io/badge/server-macOS%20%7C%20Linux-444)
![App](https://img.shields.io/badge/app-iOS%20%7C%20Android-444)
![Rust](https://img.shields.io/badge/built%20with-Rust-b7410e)

[English](README.md) · **Tiếng Việt**

[Bắt đầu nhanh](#bắt-đầu-nhanh) · [Tính năng](#tính-năng) · [AI agent](#để-ai-agent-sửa-bug) · [Cách hoạt động](#cách-hoạt-động) · [Đóng góp](#đóng-góp)

<img src="docs/hero.vi.webp" width="860" alt="Ba màn hình điện thoại: danh sách máy ảo, khoanh vùng lỗi và bảng công cụ">

</div>

## Bắt đầu nhanh

**1. Cài server** trên máy tính đang chạy máy ảo:

```sh
curl -fsSL https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/install.sh | sh
```

**2. Cài app** lên điện thoại:

- **Android 8 trở lên:** tải [remote-simulator.apk](https://github.com/dungkhoai/remote-simulator/releases/latest/download/remote-simulator.apk) rồi mở tệp.
- **iPhone, iOS 17 trở lên:** [build bằng Xcode](#build-từ-mã-nguồn).

**3. Chạy server rồi quét mã QR** bằng app, hoặc bằng camera của điện thoại:

```sh
remote-simulator
```

Vậy là xong. Chọn một máy ảo và bắt đầu dùng.

### Cần có gì

| Máy tính | iOS Simulator | Máy ảo Android | Cần cài |
| --- | :---: | :---: | --- |
| **Mac** chip Apple | ✅ | ✅ | Xcode; thêm Android Studio nếu dùng Android |
| **Linux** x86_64 | — | ✅ | Android Studio hoặc Android SDK |
| **Windows** | — | Sẽ có | |

Apple chỉ làm iOS Simulator cho macOS. Bản Linux còn mới, gặp lỗi thì [báo giúp nhé](https://github.com/dungkhoai/remote-simulator/issues).

## Tính năng

- 📱 **Như cầm máy thật.** Hình trực tiếp, toàn màn hình. Chạm, vuốt, chụm hai ngón, xoay, khoá và gõ chữ trên máy ảo.
- 🐞 **Khoanh bug trên màn hình.** Vẽ quanh chỗ lỗi rồi ghi chú. Báo cáo giữ ảnh cắt, toạ độ, log 2 phút gần nhất và file crash nếu có.
- 🗂️ **Lịch sử bug.** Tìm, sửa và xoá các báo cáo cũ, theo dõi theo trạng thái Chưa sửa, Đang sửa, Đã sửa.
- 🤖 **Sẵn sàng cho AI agent.** Có MCP server để Claude Code, Codex, Cursor và các agent khác đọc báo cáo rồi sửa.
- 📏 **Đo.** Thước đo, mã màu, lưới 8 pt, khung hình/giây, CPU và RAM.
- 🎥 **Ghi lại.** Chụp ảnh, quay video, log trực tiếp có bộ lọc.
- 🌍 **Dùng được cả khi ra ngoài.** Cùng Wi‑Fi thì nối thẳng và mã hoá, khác mạng thì bật kết nối từ xa để đi qua Cloudflare Tunnel miễn phí. Không cần tài khoản hay mở cổng.

App và server có tiếng Việt và tiếng Anh.

<table>
  <tr>
    <td><img src="docs/screenshots/vi/tools.jpg" width="200" alt="Bảng công cụ trên máy ảo iOS"></td>
    <td><img src="docs/screenshots/vi/ruler.jpg" width="200" alt="Thước đo theo point"></td>
    <td><img src="docs/screenshots/vi/android.jpg" width="200" alt="Bảng công cụ trên máy ảo Android, có nút Quay lại"></td>
    <td><img src="docs/screenshots/vi/android-mark-bug.jpg" width="200" alt="Khoanh vùng lỗi trên máy ảo Android, đo bằng dp"></td>
  </tr>
  <tr>
    <td align="center">Công cụ</td>
    <td align="center">Thước đo</td>
    <td align="center">Máy ảo Android</td>
    <td align="center">Khoanh bug trên Android</td>
  </tr>
</table>

## Để AI agent sửa bug

Khoanh bug trên điện thoại, rồi bảo agent: *“sửa bug tôi vừa khoanh”*.

```sh
remote-simulator mcp --install
```

Lệnh này thêm công cụ vào Claude Code cho mọi dự án, và in cách nối Codex, Cursor cùng các agent khác. Server tắt vẫn dùng được.

| Công cụ | Tác dụng |
| --- | --- |
| `list_bugs` | Liệt kê báo cáo, lọc theo app, nền tảng hoặc trạng thái |
| `get_bug` | Trả về một báo cáo kèm ảnh từng vùng, ảnh toàn màn hình và cuối log |
| `set_bug_status` | Đánh dấu bug chưa sửa, đang sửa hoặc đã sửa, không đổi gì khác |

<details>
<summary>Nối qua HTTP</summary>

Khi server đang chạy, MCP cũng có ở `/mcp`. Server in sẵn lệnh này khi khởi động:

```sh
claude mcp add --transport http simulator-bugs http://127.0.0.1:7444/mcp --header "Authorization: Bearer $(cat ~/.config/remote-simulator/token)"
```

Token này cho toàn quyền điều khiển máy ảo, chỉ đưa cho agent bạn tin.

</details>

## Chạy nền

Đóng Terminal mà server vẫn chạy. Bị lỗi thì tự chạy lại.

| Lệnh | Tác dụng |
| --- | --- |
| `remote-simulator start` | Chạy nền tới khi bạn đăng xuất |
| `remote-simulator start --login` | Tự chạy cả mỗi lần đăng nhập |
| `remote-simulator status` | Cho biết server có đang chạy không, và địa chỉ |
| `remote-simulator qr` | Hiện lại mã QR |
| `remote-simulator stop` | Dừng, và không tự chạy khi đăng nhập nữa |
| `remote-simulator remote on` | Cho kết nối từ ngoài mạng của bạn. `remote off` để đóng lại |
| `remote-simulator update` | Cài bản mới nhất và chạy lại server nền |

Trên Mac có thể mở **Remote Simulator** từ danh sách ứng dụng. Khi server chạy nền, icon trên thanh menu cho xem trạng thái, mã QR, và để bật tắt kết nối từ xa, cập nhật, chạy lại hoặc dừng.

Máy Linux chỉ vào qua SSH thì chạy `loginctl enable-linger` một lần, để server không tắt khi bạn thoát.

<details>
<summary><b>Tuỳ chọn của server</b></summary>

Dùng được với cả `remote-simulator` và `remote-simulator start`. Muốn đổi thì chạy lại `start`.

| Tuỳ chọn | Tác dụng |
| --- | --- |
| `--tunnel` | Bật sẵn kết nối từ xa khi chạy. Mặc định chỉ dùng trong mạng nội bộ |
| `--no-tunnel` | Không bao giờ cho bật kết nối từ xa |
| `--no-menubar` | Ẩn icon trên thanh menu của Mac |
| `--public-origin https://sim.example.com` | Dùng tunnel riêng có địa chỉ cố định, trỏ về `http://127.0.0.1:7444` |
| `--mailbox https://ntfy.example.com` | Dùng server ntfy riêng cho [hộp thư](#cách-hoạt-động). Để rỗng (`--mailbox ""`) thì tắt hộp thư |
| `--max-bitrate 8` | Giới hạn Mbps của hình |
| `--device <udid>` | Bật sẵn một máy ảo khi chạy. Với Android thì dùng `avd-<tên AVD>` |
| `--reports-dir <thư mục>` | Lưu báo cáo bug ở thư mục khác |
| `--reset-token` | Đổi token, mọi điện thoại phải ghép nối lại |

</details>

<details>
<summary><b>Mẹo và giới hạn đã biết</b></summary>

**Gõ chữ**

- Bật “Bàn phím của máy ảo” một lần cho mỗi máy ảo, rồi gõ trên máy ảo như điện thoại thật.
- Hoặc gõ bằng bàn phím điện thoại rồi gửi sang. Cách này nhập được tiếng Việt và emoji.

**iOS**

- `print()` không vào log hệ thống nên không hiện trong mục Log. Dùng `Logger` hoặc `NSLog`.
- Vừa chuyển app thì log, CPU và báo bug có thể còn ghi app cũ trong vài giây.
- Khi Device Hub của Xcode 27 đang mở, nút bấm hoặc cảm ứng có thể không ăn, và chỉ gửi được chữ không dấu. App sẽ báo; bấm “Sửa” thì hết nhưng các app đang mở trong máy ảo bị đóng.
- iPhone Duo không hiện trong danh sách.

**Android**

- Máy ảo chạy không có cửa sổ trên máy tính, và vẫn chạy khi server dừng.
- Chỉ có máy ảo, chưa có điện thoại cắm cáp.
- Trước Android 14, video quay tự dừng sau 3 phút.

**Số đo**

- Khung hình/giây là ước lượng từ luồng hình, đứng yên thì về gần 0.
- CPU và RAM chỉ để so sánh tương đối, không thay cho số đo trên điện thoại thật.

</details>

## Cách hoạt động

```mermaid
flowchart LR
  P["📱 App điện thoại"] -- "Cùng Wi‑Fi: TLS, ghim chứng chỉ" --> S["🖥️ Server (Rust)"]
  P -. "Khác mạng: Cloudflare Tunnel" .-> S
  S -- "Baguette, simctl" --> I["iOS Simulator"]
  S -- "scrcpy, adb" --> A["Máy ảo Android"]
  S --> R["Báo cáo bug"]
  G["🤖 AI agent"] -- MCP --> R
```

Server chạy trên máy tính của bạn, nên máy phải bật và có mạng. App luôn ưu tiên nối thẳng qua Wi‑Fi.

Địa chỉ Cloudflare miễn phí đổi mỗi lần server khởi động lại. Server để địa chỉ mới, có chữ ký, vào một hộp thư trên ntfy.sh có tên suy ra từ token, và app tự đọc. Bạn không phải quét lại mã.

Báo cáo bug là các tệp thường trong `~/remote-simulator/bug-reports`: một tệp `report.md`, kèm ảnh và log bên cạnh.

### Bảo mật

- **Mã QR cho toàn quyền điều khiển máy ảo, đừng chia sẻ.** Lỡ lộ thì chạy với `--reset-token`.
- Mã là liên kết tới một trang trong kho mã này để mở app. Phần bí mật nằm sau dấu `#`, trình duyệt không bao giờ gửi phần đó lên mạng.
- Cùng Wi‑Fi thì dữ liệu được mã hoá, và app chỉ nhận đúng chứng chỉ có trong mã QR.
- Cloudflare giải mã được dữ liệu đi qua tunnel của họ. Tunnel này tắt cho tới khi bạn bật kết nối từ xa.

## Build từ mã nguồn

**Server:** cài Rust rồi chạy `./start.sh`. Lệnh và tuỳ chọn giống hệt, báo cáo bug lưu vào `bug-reports/` trong thư mục này.

**App iPhone:** cài [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`), rồi:

```sh
git clone https://github.com/dungkhoai/remote-simulator.git
cd remote-simulator/app/ios && xcodegen generate && open RemoteSimulator.xcodeproj
```

Trong Xcode, chọn Team ở mục Signing & Capabilities, đổi Bundle Identifier nếu bị trùng, chọn iPhone rồi bấm Run.

**App Android:** mở `app/android` bằng Android Studio rồi bấm Run.

<details>
<summary><b>Cấu trúc dự án</b></summary>

| Đường dẫn | Bên trong |
| --- | --- |
| `server/` | Server viết bằng Rust: `main.rs` tuỳ chọn và đường dẫn, `setup.rs` token, chứng chỉ, tunnel và mã QR, `service.rs` chạy nền, `live.rs` luồng hình, cảm ứng và log, `api.rs` công cụ và báo bug, `android.rs` phần riêng của Android, `mcp.rs` MCP server |
| `app/ios/` | App iPhone viết bằng SwiftUI, dự án sinh từ `project.yml` |
| `app/android/` | App Android viết bằng Kotlin và Jetpack Compose |
| `docs/pair/` | Trang mở app sau khi quét mã QR |

Baguette 0.6.2 và scrcpy-server 5.2 được tải ở lần dùng đầu và kiểm tra mã băm. Phiên bản được ghim vì chúng dựa vào các giao diện nội bộ, thay đổi theo từng bản.

</details>

## Đóng góp

Rất hoan nghênh báo lỗi, ý tưởng và pull request.

- **Gặp lỗi?** [Mở issue](https://github.com/dungkhoai/remote-simulator/issues), ghi rõ điện thoại, máy tính và phiên bản máy ảo.
- **Sửa mã nguồn?** Chạy kiểm thử trước: `cargo test` trong `server/`, và `./gradlew :app:testDebugUnitTest` trong `app/android/`.
- **Chỗ đang cần giúp:** server cho Windows, thử server Linux trên nhiều bản phân phối, và dịch thêm ngôn ngữ.

## Giấy phép

[MIT](LICENSE). Dựa trên [Baguette](https://github.com/tddworks/baguette) và [scrcpy](https://github.com/Genymobile/scrcpy), đều dùng giấy phép Apache-2.0, được tải riêng và không nằm trong mã nguồn này.
