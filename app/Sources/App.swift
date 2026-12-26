import AVFoundation
import SwiftUI

@main
struct RemoteSimulatorApp: App {
    @State private var macs = Pairing.all()
    @AppStorage("mac") private var selected = "" // chứng chỉ của máy Mac đang chọn
    @State private var incoming: Pairing?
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
                    PairView { incoming = $0 }
                }
            }
            .sheet(isPresented: $adding) {
                PairView { p in
                    adding = false
                    // Đợi bảng đóng xong mới hiện được hộp hỏi.
                    Task { try? await Task.sleep(for: .milliseconds(600)); incoming = p }
                }
            }
            .onOpenURL { incoming = Pairing(link: $0.absoluteString) }
            .alert("Ghép nối với \(incoming?.n ?? "")?", isPresented: Binding(get: { incoming != nil }, set: { if !$0 { incoming = nil } })) {
                Button("Ghép nối") { [incoming] in
                    guard let incoming else { return }
                    incoming.save()
                    macs = Pairing.all()
                    selected = incoming.f
                }
                Button("Huỷ", role: .cancel) {}
            } message: { Text("Chỉ ghép nối nếu mã này đến từ máy Mac của bạn.") }
        }
    }
}

struct PairView: View {
    let onPair: (Pairing) -> Void
    @State private var error: String?

    var body: some View {
        VStack(spacing: 20) {
            Text("Ghép nối với máy Mac").font(.title2.bold())
            Text("Chạy server trên máy Mac rồi quét mã QR hiện ra.").multilineTextAlignment(.center).foregroundStyle(.secondary)
            QRScanner { handle($0) }
                .frame(maxWidth: 360).aspectRatio(1, contentMode: .fit)
                .clipShape(RoundedRectangle(cornerRadius: 20))
            if let error { Text(error).foregroundStyle(.red).font(.callout) }
            PasteButton(payloadType: String.self) { s in
                Task { @MainActor in handle(s.first ?? "") }
            }
            Text("Hoặc dán liên kết ghép nối").font(.footnote).foregroundStyle(.secondary)
        }
        .padding()
    }
    private func handle(_ s: String) {
        if let p = Pairing(link: s) { error = nil; onPair(p) } else { error = "Đây không phải mã của Remote Simulator." }
    }
}

struct QRScanner: UIViewRepresentable {
    let onCode: (String) -> Void
    func makeCoordinator() -> Coordinator { Coordinator(onCode) }
    func makeUIView(context: Context) -> Preview {
        let v = Preview()
        v.backgroundColor = .secondarySystemBackground
        v.preview.videoGravity = .resizeAspectFill
        v.preview.session = context.coordinator.session
        context.coordinator.start()
        return v
    }
    func updateUIView(_ v: Preview, context: Context) {}
    static func dismantleUIView(_ v: Preview, coordinator c: Coordinator) { c.queue.async { c.session.stopRunning() } }

    final class Preview: UIView {
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        var preview: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }
    }
    final class Coordinator: NSObject, AVCaptureMetadataOutputObjectsDelegate, @unchecked Sendable {
        let session = AVCaptureSession(), queue = DispatchQueue(label: "qr"), onCode: (String) -> Void
        private var last = ""
        init(_ f: @escaping (String) -> Void) { onCode = f }
        func start() {
            Task {
                guard await AVCaptureDevice.requestAccess(for: .video) else { return }
                queue.async { [self] in
                    guard let cam = AVCaptureDevice.default(for: .video), let input = try? AVCaptureDeviceInput(device: cam), session.canAddInput(input) else { return }
                    let out = AVCaptureMetadataOutput()
                    session.addInput(input)
                    session.addOutput(out)
                    out.setMetadataObjectsDelegate(self, queue: .main)
                    out.metadataObjectTypes = [.qr]
                    session.startRunning()
                }
            }
        }
        func metadataOutput(_ o: AVCaptureMetadataOutput, didOutput objs: [AVMetadataObject], from c: AVCaptureConnection) {
            guard let s = (objs.first as? AVMetadataMachineReadableCodeObject)?.stringValue, s != last else { return }
            last = s
            onCode(s)
        }
    }
}

struct DevicesView: View {
    let pairing: Pairing, macs: [Pairing]
    let onSelect: (String) -> Void, onAdd: () -> Void, onUnpair: () -> Void
    @State private var host: Host?
    @State private var sims: [Simulator] = []
    @State private var error: String?
    @State private var busy: String?
    @State private var active: Simulator?
    @State private var confirmUnpair = false

    var body: some View {
        NavigationStack {
            List {
                if let error {
                    Section {
                        Label(error, systemImage: "wifi.exclamationmark")
                        Button("Thử lại") { Task { await load(reconnect: true) } }
                    } footer: { Text("Kiểm tra máy Mac đang bật, có mạng và server đang chạy.") }
                }
                if let host, error == nil { Label(host.isLAN ? "Kết nối qua Wi-Fi" : "Kết nối từ xa", systemImage: host.isLAN ? "wifi" : "globe").foregroundStyle(.secondary) }
                if host == nil && error == nil { HStack { ProgressView(); Text("Đang kết nối…") } }
                section("Đang bật", sims.filter(\.booted))
                section("Đã tắt", sims.filter { !$0.booted })
            }
            .navigationTitle(pairing.n)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Picker("Máy Mac", selection: Binding { pairing.f } set: { onSelect($0) }) {
                            ForEach(macs, id: \.f) { Text($0.n).tag($0.f) }
                        }.pickerStyle(.inline)
                        Button("Thêm máy Mac", systemImage: "plus", action: onAdd)
                        Button("Huỷ ghép nối máy này", systemImage: "trash", role: .destructive) { confirmUnpair = true }
                    } label: { Label("Máy Mac", systemImage: "desktopcomputer") }
                }
            }
            .confirmationDialog("Huỷ ghép nối với \(pairing.n)?", isPresented: $confirmUnpair, titleVisibility: .visible) {
                Button("Huỷ ghép nối", role: .destructive, action: onUnpair)
            }
            .refreshable { await load(reconnect: true) }
            .task { await load(reconnect: true) }
        }
        .fullScreenCover(item: $active, onDismiss: { Task { await load(reconnect: false) } }) { s in
            if let host { SimulatorScreen(host: host, sim: s) }
        }
    }

    @ViewBuilder private func section(_ title: String, _ items: [Simulator]) -> some View {
        if !items.isEmpty {
            Section(title) {
                ForEach(items) { s in
                    Button { Task { await open(s) } } label: {
                        HStack {
                            VStack(alignment: .leading) { Text(s.name); Text(s.os).font(.caption).foregroundStyle(.secondary) }
                            Spacer()
                            if busy == s.id { ProgressView() }
                        }.contentShape(Rectangle())
                    }
                    .tint(.primary).disabled(busy != nil)
                    .swipeActions {
                        if s.booted { Button("Tắt máy", role: .destructive) { Task { await act(s) { try await $0.shutdown(s.id) } } } }
                    }
                }
            }
        }
    }
    private func load(reconnect: Bool) async {
        do {
            if reconnect || host == nil { host = try await Host.connect(pairing.latest) }
            sims = try await host!.simulators()
            error = nil
        } catch is CancellationError {} catch { self.error = error.localizedDescription }
    }
    private func act(_ s: Simulator, _ f: (Host) async throws -> Void) async {
        guard let host else { return }
        busy = s.id
        defer { busy = nil }
        do { try await f(host) } catch { self.error = error.localizedDescription }
        await load(reconnect: false)
    }
    private func open(_ s: Simulator) async {
        guard let host else { return }
        busy = s.id
        defer { busy = nil }
        do { try await host.start(s.id); active = s } catch { self.error = error.localizedDescription }
    }
}
