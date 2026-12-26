from pathlib import Path

DATA = Path.home() / "Library/Application Support/ios-remote-simulator"
_repo = Path(__file__).resolve().parents[2]
# Chạy từ mã nguồn thì lưu bug cạnh mã nguồn, cài thành lệnh thì lưu trong thư mục người dùng.
REPORTS = _repo / "bug-reports" if (_repo / "start.sh").exists() else Path.home() / "ios-remote-simulator/bug-reports"
