# Remote Simulator

[English](README.md) | **Tiếng Việt**

Điều khiển và test app trên iOS Simulator và máy ảo Android của máy Mac bằng iPhone hoặc điện thoại Android. App hiện simulator toàn màn hình, công cụ nằm trong một nút nổi kéo được.

<table>
  <tr>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/vi/devices.jpg" width="240" alt="Danh sách máy ảo iOS và Android trên máy Mac"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/vi/tools.jpg" width="240" alt="Bảng công cụ trên máy ảo iOS"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/vi/mark-bug.jpg" width="240" alt="Khoanh vùng lỗi và ghi chú"></td>
  </tr>
  <tr>
    <td align="center">Máy ảo trên máy Mac</td>
    <td align="center">Công cụ</td>
    <td align="center">Khoanh bug</td>
  </tr>
  <tr>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/vi/ruler.jpg" width="240" alt="Thước đo theo point"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/vi/android.jpg" width="240" alt="Bảng công cụ trên máy ảo Android, có nút Quay lại"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/vi/android-mark-bug.jpg" width="240" alt="Khoanh vùng lỗi trên máy ảo Android, đo bằng dp"></td>
  </tr>
  <tr>
    <td align="center">Thước đo</td>
    <td align="center">Máy ảo Android</td>
    <td align="center">Khoanh bug trên Android</td>
  </tr>
</table>

## Cài server trên máy Mac

Cần chip Apple và Xcode. Một lệnh cài hết phần còn lại:

```sh
curl -fsSL https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/install.sh | sh
```

Sau đó chạy, server in ra mã QR:

```sh
remote-simulator
```

Lần chạy đầu có tải Baguette (46 MB, có kiểm tra mã băm). Muốn cập nhật thì chạy lại lệnh cài. Muốn chạy từ mã nguồn thì cài Rust (`brew install rust`) rồi dùng `./start.sh`.

## Cài app lên điện thoại Android

Cần Android 8 trở lên. Trên điện thoại, tải [remote-simulator.apk](https://github.com/dungkhoai/remote-simulator/releases/latest/download/remote-simulator.apk), mở tệp và cho phép trình duyệt cài app khi Android hỏi. Mở app và quét mã QR. Muốn cập nhật thì cài APK mới đè lên bản cũ.

Muốn tự build thì mở `app/android` bằng Android Studio rồi bấm Run.

<table>
  <tr>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/android-app-devices.jpg" width="240" alt="Danh sách máy trong app Android"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/android-app-tools.jpg" width="240" alt="Bảng công cụ trong app Android"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/docs/screenshots/android-app-logs.jpg" width="240" alt="Log trực tiếp trong app Android"></td>
  </tr>
</table>

## Cài app lên iPhone

```sh
cd app/ios && xcodegen generate && open RemoteSimulator.xcodeproj
```

Trong Xcode, chọn Team ở mục Signing & Capabilities, đổi Bundle Identifier nếu bị trùng, chọn iPhone rồi bấm Run. Mở app và quét mã QR. Nút máy tính ở góc trên để thêm và chuyển giữa nhiều máy Mac.

## Máy ảo Android

Nếu máy Mac có Android SDK (cài kèm Android Studio), các máy ảo Android hiện chung trong danh sách và dùng được mọi công cụ bên dưới. Khác biệt:

- Có thêm nút Back, số đo tính bằng dp thay cho pt.
- Máy ảo chạy không có cửa sổ trên máy Mac, và vẫn chạy khi server dừng, giống máy ảo iOS.
- Chỉ có máy ảo, chưa có điện thoại Android cắm cáp.
- Danh sách app hiện theo tên gói.
- Trước Android 14, video quay tự dừng sau 3 phút.

Lần kết nối đầu có tải scrcpy-server (0,7 MB, có kiểm tra mã băm).

## Kết nối

| | Đường đi | Khi nào |
| --- | --- | --- |
| Cùng Wi-Fi | Thẳng từ điện thoại tới máy Mac, mã hoá, ghim chứng chỉ theo mã QR | Luôn được ưu tiên |
| Khác mạng | Qua Cloudflare Tunnel, không cần tài khoản hay mở cổng | Khi không tới được máy Mac trong Wi-Fi |

Địa chỉ Cloudflare miễn phí đổi mỗi lần server khởi động lại. Server để địa chỉ mới, có chữ ký, vào một hộp thư trên ntfy.sh có tên suy ra từ token; app tự đọc nên không phải quét lại mã.

Khi đi qua Cloudflare, họ giải mã được dữ liệu trên đường truyền. Muốn chỉ dùng Wi-Fi, chạy với `--no-tunnel`.

## Công cụ

| Nhóm | Có gì |
| --- | --- |
| Điều khiển | Chạm, vuốt, chụm hai ngón, về màn hình chính, đa nhiệm, khoá, xoay, bàn phím, mở app hoặc liên kết |
| Đo | Thước đo theo point, mã màu, lưới 8 pt, khung hình/giây, CPU và RAM của app đang mở |
| Ghi lại | Chụp ảnh, quay video, log trực tiếp, khoanh bug theo vùng, báo bug |

**Bàn phím** có hai cách nhập:

- Bật công tắc "Bàn phím của máy ảo", rồi chạm vào ô nhập và gõ trên máy ảo như điện thoại thật. Chỉ cần bật một lần cho mỗi máy ảo.
- Gõ bằng bàn phím điện thoại rồi gửi sang. Cách này nhập được tiếng Việt và emoji.

**Khoanh bug:** màn hình đứng lại, kéo để vẽ vùng lỗi rồi ghi chú cho vùng đó. Chạm vào vùng để sửa hoặc xoá. Có thể khoanh nhiều vùng, mỗi vùng có ảnh cắt và toạ độ riêng trong báo cáo.

Cả hai kiểu báo bug lưu vào `~/remote-simulator/bug-reports` (hoặc `bug-reports/` cạnh mã nguồn khi chạy `./start.sh`): `report.md`, ảnh đã khoanh, log 2 phút gần nhất và file crash trong 15 phút gần nhất nếu có.

## Cho agent đọc bug (MCP)

Hai công cụ, chỉ đọc: `list_bugs` (danh sách, lọc được theo app hoặc nền tảng) và `get_bug` (báo cáo, ảnh từng vùng, ảnh toàn màn hình, cuối log).

Trên cùng máy Mac, server không cần đang chạy:

```sh
remote-simulator mcp --install
```

Lệnh này thêm công cụ vào Claude Code cho mọi dự án, và in cách nối Codex, Cursor cùng các agent khác. Chạy từ mã nguồn thì dùng `./start.sh mcp --install`. Server tự hướng dẫn agent cách dùng, nên bạn chỉ cần nói "sửa bug tôi vừa khoanh".

Khi server đang chạy, MCP cũng có ở `/mcp` qua HTTP với cùng token. Server in sẵn lệnh này dưới mã QR khi khởi động:

```sh
claude mcp add --transport http simulator-bugs http://127.0.0.1:7444/mcp --header "Authorization: Bearer $(cat ~/.config/remote-simulator/token)"
```

Token này cho toàn quyền điều khiển simulator, chỉ đưa cho agent bạn tin.

## Tuỳ chọn của server

- `--no-tunnel`: chỉ dùng trong Wi-Fi.
- `--public-origin https://sim.example.com`: dùng tunnel riêng có địa chỉ cố định, trỏ về `http://127.0.0.1:7444`.
- `--mailbox https://ntfy.example.com`: dùng server ntfy riêng cho hộp thư, để rỗng (`--mailbox ""`) thì tắt.
- `--max-bitrate 8`: giới hạn Mbps của hình.
- `--device <udid>`: bật sẵn một simulator khi chạy. Với Android thì dùng `avd-<tên AVD>`. Cũng có thể bật từ danh sách trong app.
- `--reset-token`: đổi token, mọi điện thoại phải ghép nối lại.

## Cần biết

- Mã QR cho toàn quyền điều khiển simulator, đừng chia sẻ. Token và khoá nằm ở `~/.config/remote-simulator`.
- `print()` không vào log hệ thống nên không hiện trong mục Log. Dùng `Logger` hoặc `NSLog`.
- Vừa chuyển app thì mục log, CPU và báo bug có thể còn ghi app cũ trong vài giây, vì iOS báo chậm.
- Số khung/s là ước lượng từ luồng hình, đứng yên thì về gần 0.
- iPhone Duo không hiện trong danh sách.
- CPU và RAM đo trên máy Mac, chỉ để so sánh tương đối, không thay cho số đo trên điện thoại thật.
- Mở Device Hub của Xcode 27 thì nút Home, khoá có thể không ăn, đôi khi cả cảm ứng, và chỉ gửi được chữ không dấu. App sẽ báo; bấm Sửa thì hết nhưng các app đang mở trong simulator bị đóng.

## Cấu trúc

- `server/`: server viết bằng Rust. `main.rs` là tuỳ chọn và đường dẫn, `setup.rs` là token, chứng chỉ, tunnel và mã QR, `live.rs` là luồng hình, cảm ứng và log, `api.rs` là công cụ và báo bug, `android.rs` là phần riêng của Android, `mcp.rs` là MCP.
- Baguette 0.6.2: lấy hình H.264 và gửi cảm ứng. Đã ghim phiên bản vì nó dùng API riêng của Apple; sau khi cập nhật Xcode hãy thử lại.
- scrcpy-server 5.2: phần tương tự cho Android. Giao thức của nó đổi theo phiên bản nên cũng được ghim.
- `app/ios/`: app iPhone viết bằng SwiftUI, dự án sinh từ `project.yml`.
- `app/android/`: app Android viết bằng Kotlin và Jetpack Compose.

## Giấy phép

[MIT](LICENSE). Baguette và scrcpy-server (đều Apache-2.0) được tải riêng, không nằm trong mã nguồn này.
