import SwiftUI

@main
struct RemoteSimulatorApp: App {
    @State private var macs = Pairing.all()
    @AppStorage("mac") private var selected = "" // chứng chỉ của máy Mac đang chọn
    @State private var incoming: Pairing?
    @State private var scanned: Pairing?
    @State private var adding = false

    var body: some Scene {
        WindowGroup {
            Group {
                if let mac = macs.first(where: { $0.f == selected }) ?? macs.first {
                    DevicesView(pairing: mac, macs: macs) { selected = $0 } onAdd: { adding = true } onUnpair: {
                        mac.remove()
                        macs = Pairing.all()
                    }.id(mac.t + mac.f)
                } else {
                    PairView(cancellable: false) { incoming = $0 }
                }
            }
            // Hộp hỏi chỉ hiện được khi bảng đã đóng hẳn.
            .sheet(isPresented: $adding, onDismiss: { incoming = scanned; scanned = nil }) {
                PairView(cancellable: true) { scanned = $0; adding = false }
            }
            .onAppear { (Appearance(rawValue: UserDefaults.standard.string(forKey: Appearance.key) ?? "") ?? .system).apply() }
            .onOpenURL { incoming = Pairing(link: $0.absoluteString) }
            .alert("Ghép nối với \(incoming?.n ?? "")?", isPresented: Binding { incoming != nil } set: { if !$0 { incoming = nil } }) {
                Button("Huỷ", role: .cancel) {}
                Button("Ghép nối") { [incoming] in
                    guard let incoming else { return }
                    incoming.save()
                    macs = Pairing.all()
                    selected = incoming.f
                }
            } message: { Text("Chỉ ghép nối nếu mã này đến từ máy Mac của bạn.") }
        }
    }
}

struct DevicesView: View {
    let pairing: Pairing, macs: [Pairing]
    let onSelect: (String) -> Void, onAdd: () -> Void, onUnpair: () -> Void
    @State private var host: Host?
    @State private var sims: [Simulator] = []
    @State private var offline: String?
    @State private var failure: String?
    @State private var busy: String?
    @State private var active: Simulator?
    @State private var confirmUnpair = false
    @State private var settings = false

    var body: some View {
        NavigationStack {
            List {
                if let host, !sims.isEmpty {
                    Section {
                        LabeledContent {
                            Text(host.isLAN ? "Wi-Fi" : "Từ xa")
                        } label: { RowLabel("Kết nối", host.isLAN ? "wifi" : "globe") }
                    }
                }
                // Xem được cả khi chưa có máy ảo nào.
                if let host, offline == nil {
                    Section {
                        NavigationLink { BugHistoryView(host: host) } label: { RowLabel("Lịch sử bug", "clock.arrow.circlepath") }
                    }
                }
                section("Đang bật", sims.filter(\.booted))
                section("iPhone", sims.filter { !$0.booted && !$0.isPad && !$0.isAndroid })
                section("iPad", sims.filter { !$0.booted && $0.isPad && !$0.isAndroid })
                section("Android", sims.filter { !$0.booted && $0.isAndroid })
            }
            .overlay { placeholder }
            .navigationTitle(pairing.n)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) { macMenu }
                ToolbarItem(placement: .topBarTrailing) { Button("Cài đặt", systemImage: "gearshape") { settings = true } }
            }
            .sheet(isPresented: $settings) { SettingsView() }
            .refreshable { await load(reconnect: true) }
            .task { await load(reconnect: true) }
            .alert("Huỷ ghép nối với \(pairing.n)?", isPresented: $confirmUnpair) {
                Button("Huỷ", role: .cancel) {}
                Button("Huỷ ghép nối", role: .destructive, action: onUnpair)
            } message: { Text("Muốn kết nối lại, bạn phải quét mã QR trên máy Mac này.") }
            .errorAlert("Không thực hiện được", $failure)
        }
        .fullScreenCover(item: $active, onDismiss: { Task { await load(reconnect: false) } }) { s in
            if let host { SimulatorScreen(host: host, sim: s) }
        }
    }

    @ViewBuilder private var placeholder: some View {
        if sims.isEmpty {
            if let offline {
                ContentUnavailableView {
                    Label("Không kết nối được", systemImage: "wifi.exclamationmark")
                } description: {
                    Text("Kiểm tra máy Mac đang bật, có mạng và server đang chạy.")
                    Text(offline).font(.footnote)
                } actions: {
                    Button("Thử lại") { Task { await load(reconnect: true) } }.buttonStyle(.borderedProminent)
                    GuideLink { Text("Cách dùng") }
                }
            } else if host == nil {
                ProgressView("Đang kết nối…")
            } else {
                ContentUnavailableView("Chưa có máy ảo", systemImage: "iphone.slash", description: Text("Tạo máy ảo trong Xcode hoặc Android Studio rồi kéo xuống để tải lại."))
            }
        }
    }

    private var macMenu: some View {
        Menu {
            Picker("Máy Mac", selection: Binding { pairing.f } set: { onSelect($0) }) {
                ForEach(macs, id: \.f) { Text($0.n).tag($0.f) }
            }.pickerStyle(.inline)
            Button("Thêm máy Mac", systemImage: "plus", action: onAdd)
            Button("Huỷ ghép nối", systemImage: "trash", role: .destructive) { confirmUnpair = true }
        } label: { Label("Máy Mac", systemImage: "desktopcomputer") }
    }

    @ViewBuilder private func section(_ title: LocalizedStringKey, _ items: [Simulator]) -> some View {
        if !items.isEmpty {
            Section(title) { ForEach(items) { row($0) } }
        }
    }
    private func row(_ s: Simulator) -> some View {
        Button { Task { await open(s) } } label: {
            HStack(spacing: 12) {
                Image(systemName: s.isAndroid ? "smartphone" : s.isPad ? "ipad" : "iphone").font(.title2).frame(width: 32)
                    .foregroundStyle(s.booted ? AnyShapeStyle(Color.accentColor) : AnyShapeStyle(.secondary))
                VStack(alignment: .leading, spacing: 2) {
                    Text(s.name)
                    Text(busy == s.id && !s.booted ? String(localized: "Đang bật, có thể mất một phút…") : s.os).font(.subheadline).foregroundStyle(.secondary)
                }
                Spacer()
                if busy == s.id { ProgressView() }
            }.contentShape(Rectangle())
        }
        .tint(.primary).disabled(busy != nil)
        .swipeActions { if s.booted { shutdownButton(s) } }
        .contextMenu {
            Button("Mở", systemImage: "play") { Task { await open(s) } }
            Button("Sao chép mã máy", systemImage: "doc.on.doc") { UIPasteboard.general.string = s.id }
            if s.booted { shutdownButton(s) }
        }
    }
    private func shutdownButton(_ s: Simulator) -> some View {
        Button("Tắt máy", systemImage: "power", role: .destructive) { Task { await shutdown(s) } }
    }

    private func load(reconnect: Bool) async {
        do {
            let h = if let host, !reconnect { host } else { try await Host.connect(pairing.latest) }
            sims = try await h.simulators()
            host = h // sau khi có danh sách, để không thoáng hiện "Chưa có máy ảo"
            offline = nil
        } catch is CancellationError {} catch {
            if (error as? URLError)?.code == .cancelled { return }
            offline = error.localizedDescription
            sims = []
        }
    }
    private func shutdown(_ s: Simulator) async {
        guard let host else { return }
        busy = s.id
        defer { busy = nil }
        do { try await host.shutdown(s.id) } catch { failure = error.localizedDescription }
        await load(reconnect: false)
    }
    private func open(_ s: Simulator) async {
        guard let host else { return }
        busy = s.id
        defer { busy = nil }
        do { try await host.start(s.id); active = s } catch { failure = error.localizedDescription }
    }
}
