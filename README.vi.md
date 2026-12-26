# Remote Simulator

[English](README.md) | **Tiếng Việt**

Điều khiển và test app trên iOS Simulator của máy Mac bằng iPhone. App iPhone hiện simulator toàn màn hình, công cụ nằm trong một nút nổi kéo được.

<table>
  <tr>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/ios-remote-simulator/main/docs/screenshots/devices.jpg" width="200" alt="Danh sách máy ảo trên máy Mac"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/ios-remote-simulator/main/docs/screenshots/tools.jpg" width="200" alt="Bảng công cụ trên màn hình máy ảo"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/ios-remote-simulator/main/docs/screenshots/mark-bug.jpg" width="200" alt="Khoanh vùng lỗi và ghi chú"></td>
    <td><img src="https://raw.githubusercontent.com/dungkhoai/ios-remote-simulator/main/docs/screenshots/ruler.jpg" width="200" alt="Thước đo hiện kích thước theo point"></td>
  </tr>
  <tr>
    <td align="center">Máy ảo trên máy Mac</td>
    <td align="center">Công cụ</td>
    <td align="center">Khoanh bug</td>
    <td align="center">Thước đo</td>
  </tr>
</table>

## Cài server trên máy Mac

Cần chip Apple và Xcode. Một lệnh cài hết phần còn lại:

```sh
curl -fsSL https://raw.githubusercontent.com/dungkhoai/ios-remote-simulator/main/install.sh | sh
```

Sau đó chạy, server in ra mã QR:

```sh
ios-remote-simulator
```

Lần chạy đầu có tải Baguette (46 MB, có kiểm tra mã băm). Nếu đã tải mã nguồn thì chạy `./start.sh` cũng được.

## Cài app lên iPhone

```sh
cd app && xcodegen generate && open RemoteSimulator.xcodeproj
```

Trong Xcode, chọn Team ở mục Signing & Capabilities, đổi Bundle Identifier nếu bị trùng, chọn iPhone rồi bấm Run. Mở app và quét mã QR. Nút máy tính ở góc trên để thêm và chuyển giữa nhiều máy Mac.

## Kết nối

| | Đường đi | Khi nào |
| --- | --- | --- |
| Cùng Wi-Fi | Thẳng từ iPhone tới máy Mac, mã hoá, ghim chứng chỉ theo mã QR | Luôn được ưu tiên |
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
- Gõ bằng bàn phím iPhone rồi gửi sang. Cách này nhập được tiếng Việt và emoji.

**Khoanh bug:** màn hình đứng lại, kéo để vẽ vùng lỗi rồi ghi chú cho vùng đó. Chạm vào vùng để sửa hoặc xoá. Có thể khoanh nhiều vùng, mỗi vùng có ảnh cắt và toạ độ riêng trong báo cáo.

Cả hai kiểu báo bug lưu vào `~/ios-remote-simulator/bug-reports` (hoặc `bug-reports/` cạnh mã nguồn khi chạy `./start.sh`): `report.md`, ảnh đã khoanh, log 2 phút gần nhất và file crash trong 15 phút gần nhất nếu có.

## Cho agent đọc bug (MCP)

Hai công cụ, chỉ đọc: `list_bugs` (danh sách, lọc được theo app) và `get_bug` (báo cáo, ảnh từng vùng, ảnh toàn màn hình, cuối log).

Trên cùng máy Mac, server không cần đang chạy:

```sh
claude mcp add --scope user ios-bugs -- ios-remote-simulator mcp
```

Khi server đang chạy, MCP cũng có ở `/mcp` qua HTTP với cùng token, ví dụ:

```sh
claude mcp add --transport http ios-bugs http://127.0.0.1:7444/mcp --header "Authorization: Bearer $(cat ~/.config/ios-remote-simulator/token)"
```

Token này cho toàn quyền điều khiển simulator, chỉ đưa cho agent bạn tin.

## Tuỳ chọn của server

- `--no-tunnel`: chỉ dùng trong Wi-Fi.
- `--public-origin https://sim.example.com`: dùng tunnel riêng có địa chỉ cố định, trỏ về `http://127.0.0.1:7444`.
- `--mailbox https://ntfy.example.com`: dùng server ntfy riêng cho hộp thư, để rỗng (`--mailbox ""`) thì tắt.
- `--max-bitrate 8`: giới hạn Mbps của hình.
- `--device <udid>`: bật sẵn một simulator khi chạy. Cũng có thể bật từ danh sách trong app.
- `--reset-token`: đổi token, mọi điện thoại phải ghép nối lại.

## Cần biết

- Mã QR cho toàn quyền điều khiển simulator, đừng chia sẻ. Token và khoá nằm ở `~/.config/ios-remote-simulator`.
- `print()` không vào log hệ thống nên không hiện trong mục Log. Dùng `Logger` hoặc `NSLog`.
- Vừa chuyển app thì mục log, CPU và báo bug có thể còn ghi app cũ trong vài giây, vì iOS báo chậm.
- Số khung/s là ước lượng từ luồng hình, đứng yên thì về gần 0.
- iPhone Duo không hiện trong danh sách.
- CPU và RAM đo trên máy Mac, chỉ để so sánh tương đối, không thay cho số đo trên iPhone thật.
- Mở Device Hub của Xcode 27 thì nút Home, khoá có thể không ăn, đôi khi cả cảm ứng, và chỉ gửi được chữ không dấu. App sẽ báo; bấm Sửa thì hết nhưng các app đang mở trong simulator bị đóng.

## Cấu trúc

- `server/ios_remote_simulator/host.py`: cổng vào có xác thực (TLS trong LAN, Cloudflare tunnel từ xa), log, báo bug, CPU/RAM.
- `server/ios_remote_simulator/mcp_server.py`: MCP cho agent đọc bug.
- Baguette 0.6.2: lấy hình H.264 và gửi cảm ứng. Đã ghim phiên bản vì nó dùng API riêng của Apple; sau khi cập nhật Xcode hãy thử lại.
- `app/`: app SwiftUI, dự án sinh từ `project.yml`.

## Giấy phép

[MIT](LICENSE). Baguette (Apache-2.0) được tải riêng khi chạy lần đầu, không nằm trong mã nguồn này.
