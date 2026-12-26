import SwiftUI

let installCommand = "curl -fsSL https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/install.sh | sh"

/// Trang đầu khi chưa ghép nối máy tính nào.
struct WelcomeView: View {
    let onScan: () -> Void
    @State private var settings = false

    var body: some View {
        NavigationStack {
            StepsPage {
                Image("Logo").resizable().frame(width: 76, height: 76)
                    .shadow(color: .accentColor.opacity(0.35), radius: 20, y: 10).padding(.bottom, 8).accessibilityHidden(true)
                Text(verbatim: "Remote Simulator").font(.largeTitle.bold())
                Text("Điều khiển và test app trong máy ảo trên máy tính, ngay từ điện thoại này.").foregroundStyle(.secondary)
            } steps: {
                StepRow(1, "Cài server trên máy tính", "Dán lệnh này vào Terminal.") {
                    CodeBlock(installCommand)
                    ShareLink(item: installCommand) { Label("Gửi lệnh sang máy tính", systemImage: "square.and.arrow.up") }
                        .font(.subheadline.weight(.medium)).padding(.vertical, 4)
                }
                Divider()
                StepRow(2, "Chạy server", "Mã QR để quét sẽ hiện trong Terminal.") { CodeBlock("remote-simulator") }
            } button: {
                Button(action: onScan) { StepsPageLabel("Quét mã QR", "qrcode.viewfinder") }
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .topBarTrailing) { Button("Cài đặt", systemImage: "gearshape") { settings = true } } }
            .sheet(isPresented: $settings) { SettingsView() }
        }
    }
}

/// Khi không nối được tới máy tính đã ghép nối.
struct OfflineView: View {
    let reason: String, onRetry: () async -> Void, onScan: () -> Void
    @State private var retrying = false

    var body: some View {
        StepsPage {
            Image(systemName: "wifi.exclamationmark").font(.system(size: 34, weight: .medium)).foregroundStyle(.orange)
                .frame(width: 76, height: 76).background(.orange.opacity(0.15), in: Circle()).padding(.bottom, 8).accessibilityHidden(true)
            Text("Không kết nối được").font(.title.bold())
            Text(reason).foregroundStyle(.secondary)
        } steps: {
            StepRow(1, "Kiểm tra máy tính", "Máy đang bật, không ngủ và có mạng.") {}
            Divider()
            StepRow(2, "Chạy lại server", "Mở Terminal trên máy tính và chạy lệnh này.") { CodeBlock("remote-simulator") }
            Divider()
            StepRow(3, "Vẫn không được thì ghép nối lại", "Cần làm khi mã ghép nối đã đổi.") {
                Button(action: onScan) { Label("Quét mã QR", systemImage: "qrcode.viewfinder") }
                    .font(.subheadline.weight(.medium)).padding(.vertical, 4)
            }
        } button: {
            Button {
                retrying = true
                Task { await onRetry(); retrying = false }
            } label: {
                if retrying { HStack(spacing: 10) { ProgressView(); Text("Đang kết nối…").font(.headline) }.frame(maxWidth: 480).padding(.vertical, 6) } else { StepsPageLabel("Thử lại", "arrow.clockwise") }
            }.disabled(retrying)
        }
    }
}

/// Phần đầu ở giữa, khung các bước, và một nút lớn luôn nằm dưới cùng.
struct StepsPage<H: View, S: View, B: View>: View {
    @ViewBuilder let header: H
    @ViewBuilder let steps: S
    @ViewBuilder let button: B

    var body: some View {
        ScrollView {
            VStack(spacing: 24) {
                VStack(spacing: 12) { header }.multilineTextAlignment(.center)
                VStack(alignment: .leading, spacing: 14) {
                    steps
                    Divider()
                    GuideLink {
                        HStack(spacing: 12) {
                            Image(systemName: "questionmark.circle").font(.title3).frame(width: 28)
                            Text("Xem hướng dẫn đầy đủ").foregroundStyle(Color.primary)
                            Spacer()
                            Image(systemName: "arrow.up.right").font(.footnote.weight(.semibold)).foregroundStyle(Color(.tertiaryLabel))
                        }.contentShape(Rectangle())
                    }
                }
                .padding(16)
                .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 24, style: .continuous))
            }
            .frame(maxWidth: 520).padding(.horizontal, 20).padding(.bottom, 24).frame(maxWidth: .infinity)
        }
        .background(Color(.systemGroupedBackground))
        .safeAreaInset(edge: .bottom) {
            button
                .buttonStyle(.borderedProminent).buttonBorderShape(.capsule).controlSize(.large)
                .padding(.horizontal, 20).padding(.vertical, 12).frame(maxWidth: .infinity)
                .background { // mờ dần để nội dung không bị cắt ngang
                    LinearGradient(stops: [.init(color: Color(.systemGroupedBackground).opacity(0), location: 0), .init(color: Color(.systemGroupedBackground), location: 0.2)], startPoint: .top, endPoint: .bottom).ignoresSafeArea()
                }
            }
    }
}

/// Chữ của nút lớn trong StepsPage.
struct StepsPageLabel: View {
    let title: LocalizedStringKey, icon: String
    init(_ title: LocalizedStringKey, _ icon: String) { self.title = title; self.icon = icon }
    var body: some View { Label(title, systemImage: icon).font(.headline).frame(maxWidth: 480).padding(.vertical, 6) }
}

struct StepRow<C: View>: View {
    let n: Int, title: LocalizedStringKey, detail: LocalizedStringKey, more: C
    init(_ n: Int, _ title: LocalizedStringKey, _ detail: LocalizedStringKey, @ViewBuilder _ more: () -> C) {
        self.n = n; self.title = title; self.detail = detail; self.more = more()
    }
    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Text(verbatim: "\(n)").font(.subheadline.bold()).foregroundStyle(.tint).frame(width: 28, height: 28).background(.tint.opacity(0.14), in: Circle())
            VStack(alignment: .leading, spacing: 8) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.headline)
                    Text(detail).font(.subheadline).foregroundStyle(.secondary)
                }.accessibilityElement(children: .combine)
                more
            }.frame(maxWidth: .infinity, alignment: .leading).padding(.top, 3)
        }
    }
}

struct CodeBlock: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View {
        Text(verbatim: text).font(.footnote.monospaced()).textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading).padding(10)
            .background(Color(.tertiarySystemFill), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
}
