import AVFoundation
import SwiftUI

/// Hiển thị hình và chuyển cảm ứng. View con giữ toạ độ thô của simulator, phép xoay của UIKit tự quy đổi điểm chạm.
struct SimCanvas: UIViewRepresentable {
    @ObservedObject var sim: SimSession
    func makeUIView(context: Context) -> CanvasView { CanvasView(sim) }
    func updateUIView(_ v: CanvasView, context: Context) { v.setNeedsLayout() }

    final class CanvasView: UIView {
        private let sim: SimSession, raw = UIView()
        private var fingers: [UITouch] = []
        private var mode = 0 // 0 nghỉ, 1 một ngón, 2 hai ngón, 3 đợi nhấc hết ngón, 4 đang chờ ngón thứ hai
        private var start = CGPoint.zero
        private var hold: Task<Void, Never>?
        private var edge = 0

        init(_ s: SimSession) {
            sim = s
            super.init(frame: .zero)
            isMultipleTouchEnabled = true
            raw.isUserInteractionEnabled = false
            raw.layer.addSublayer(s.layer)
            addSubview(raw)
        }
        required init?(coder: NSCoder) { fatalError() }

        override func layoutSubviews() {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            let sideways = abs(sim.rotation) == 90
            raw.transform = .identity
            raw.bounds = CGRect(origin: .zero, size: sideways ? CGSize(width: bounds.height, height: bounds.width) : bounds.size)
            raw.center = CGPoint(x: bounds.midX, y: bounds.midY)
            raw.transform = CGAffineTransform(rotationAngle: sim.rotation * .pi / 180)
            sim.layer.frame = raw.bounds
            CATransaction.commit()
        }
        private func point(_ t: UITouch) -> CGPoint {
            let p = t.location(in: raw)
            return CGPoint(x: min(max(p.x / max(raw.bounds.width, 1), 0), 1), y: min(max(p.y / max(raw.bounds.height, 1), 0), 1))
        }
        /// Vuốt bắt đầu ở mép dưới là cử chỉ về màn hình chính. Mã mép tính theo khung thô: 1 trái, 2 trên, 3 dưới, 4 phải.
        private func homeEdge(_ t: UITouch) -> Int {
            guard t.location(in: self).y / max(bounds.height, 1) >= 0.93 else { return 0 }
            switch sim.rotation { case 90: return 4; case -90: return 1; case 180: return 2; default: return 3 }
        }
        /// Ngón đầu được giữ lại tối đa 35 ms để biết có phải chụm hai ngón không, tránh bấm nhầm khi bắt đầu chụm.
        private func beginSingle() {
            guard mode == 4, let f = fingers.first else { return }
            hold?.cancel()
            mode = 1
            sim.touch("begin", start, edge: edge)
            if f.phase == .moved { sim.touch("move", point(f), edge: edge) }
        }
        override func touchesBegan(_ ts: Set<UITouch>, with e: UIEvent?) {
            fingers += ts
            if fingers.count == 2, mode != 2, mode != 3 {
                hold?.cancel()
                if mode == 1 { sim.touch("end", point(fingers[0]), edge: edge) }
                mode = 2
                sim.twoFingers("begin", point(fingers[0]), point(fingers[1]))
            } else if mode == 0, let f = fingers.first {
                mode = 4
                start = point(f)
                edge = homeEdge(f)
                hold = Task { [weak self] in
                    try? await Task.sleep(for: .milliseconds(35))
                    if !Task.isCancelled { self?.beginSingle() }
                }
            }
        }
        override func touchesMoved(_ ts: Set<UITouch>, with e: UIEvent?) {
            if mode == 2, fingers.count >= 2 { sim.twoFingers("move", point(fingers[0]), point(fingers[1])) }
            else if mode == 1, let f = fingers.first { sim.touch("move", point(f), edge: edge) }
        }
        override func touchesEnded(_ ts: Set<UITouch>, with e: UIEvent?) {
            if mode == 4, let f = fingers.first, ts.contains(f) { beginSingle() } // chạm rất nhanh
            if mode == 2, fingers.count >= 2, ts.contains(where: { $0 === fingers[0] || $0 === fingers[1] }) {
                sim.twoFingers("end", point(fingers[0]), point(fingers[1]))
                mode = 3
            } else if mode == 1, let f = fingers.first, ts.contains(f) {
                sim.touch("end", point(f), edge: edge)
                mode = 3
            }
            fingers.removeAll { ts.contains($0) }
            if fingers.isEmpty { mode = 0 }
        }
        override func touchesCancelled(_ ts: Set<UITouch>, with e: UIEvent?) { touchesEnded(ts, with: e) }
    }
}

struct Shared: Identifiable { let id = UUID(); let items: [Any] }
struct ShareSheet: UIViewControllerRepresentable {
    let items: [Any]
    func makeUIViewController(context: Context) -> UIActivityViewController { UIActivityViewController(activityItems: items, applicationActivities: nil) }
    func updateUIViewController(_ v: UIActivityViewController, context: Context) {}
}
struct BugDraft: Identifiable { let id = UUID(); let image: UIImage }

struct SimulatorScreen: View {
    let host: Host, device: Simulator
    @StateObject private var sim: SimSession
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase

    @State private var panel = false
    @State private var measure: MeasureMode?
    @State private var showStats = false
    @State private var stats: Stats?
    @State private var recordingSince: Date?
    @State private var busy = false
    @State private var typing = false
    @State private var showLogs = false
    @State private var showApps = false
    @State private var draft: BugDraft?
    @State private var marking: BugDraft?
    @State private var shared: Shared?
    @State private var message: String?
    @State private var hideWarning = false
    @State private var confirmRepair = false
    @State private var buttonAt: CGPoint?

    init(host: Host, sim s: Simulator) {
        self.host = host
        device = s
        _sim = StateObject(wrappedValue: SimSession(host: host, udid: s.id))
    }

    var body: some View {
        GeometryReader { geo in
            let size = fit(sim.displaySize, in: geo.size)
            ZStack {
                Color.black.ignoresSafeArea()
                SimCanvas(sim: sim)
                    .frame(width: size.width, height: size.height)
                    .overlay { if marking == nil, let measure { MeasureOverlay(sim: sim, mode: measure) } }
                    .overlay {
                        if let m = marking {
                            MarkOverlay(host: host, udid: device.id, image: m.image,
                                        points: CGSize(width: sim.displaySize.width / sim.scale, height: sim.displaySize.height / sim.scale)) { marking = nil }.id(m.id)
                        }
                    }
                    .position(x: geo.size.width / 2, y: geo.size.height / 2)
                if sim.status != .live {
                    Label(sim.status == .connecting ? "Đang mở simulator…" : "Mất kết nối, đang nối lại…", systemImage: "antenna.radiowaves.left.and.right")
                        .padding(12).background(.regularMaterial, in: Capsule())
                }
                VStack(spacing: 8) {
                    if sim.inputBlocked != nil, !hideWarning {
                        HStack(spacing: 4) {
                            Button { confirmRepair = true } label: {
                                Text("Nút hoặc cảm ứng có thể không ăn. **Sửa**").font(.subheadline).padding(.leading, 16).frame(minHeight: 44)
                            }
                            Button { hideWarning = true } label: { Image(systemName: "xmark").font(.footnote.bold()).frame(width: 40, height: 44) }.accessibilityLabel("Ẩn")
                        }.buttonStyle(.plain).foregroundStyle(.white).background(Color(red: 0.72, green: 0.33, blue: 0), in: Capsule())
                    }
                    if showStats { hud }
                    if let t = recordingSince {
                        Label { Text(t, style: .timer).monospacedDigit() } icon: { Image(systemName: "record.circle") }
                            .foregroundStyle(.white).padding(.horizontal, 12).padding(.vertical, 6).background(.red, in: Capsule())
                    }
                    Spacer()
                }.padding(.top, 64)
                if marking == nil { floating(geo.size) }
            }
        }
        .ignoresSafeArea() // tràn toàn màn hình như cầm máy thật
        .statusBarHidden()
        .persistentSystemOverlays(.hidden)
        .defersSystemGestures(on: .all)
        .onAppear { sim.open(); UIApplication.shared.isIdleTimerDisabled = true }
        .onDisappear { sim.close(); UIApplication.shared.isIdleTimerDisabled = false }
        .onChange(of: phase) { _, p in if p == .active { sim.open() } else if p == .background { sim.close() } }
        .task(id: showStats) {
            while showStats, !Task.isCancelled {
                stats = try? await host.stats(device.id)
                try? await Task.sleep(for: .seconds(1.5))
            }
        }
        .sheet(isPresented: $panel) { tools.presentationDetents([.medium, .large]) }
        .sheet(isPresented: $typing) { TypeSheet(sim: sim).presentationDetents([.height(230)]) }
        .sheet(isPresented: $showLogs) { LogView(host: host, udid: device.id) }
        .sheet(isPresented: $showApps) { AppsView(host: host, udid: device.id) }
        .sheet(item: $draft) { BugView(host: host, udid: device.id, image: $0.image) }
        .sheet(item: $shared) { ShareSheet(items: $0.items) }
        .alert("Không thực hiện được", isPresented: Binding(get: { message != nil }, set: { if !$0 { message = nil } })) {} message: { Text(message ?? "") }
        .confirmationDialog("Sửa cảm ứng?", isPresented: $confirmRepair, titleVisibility: .visible) {
            Button("Sửa và đóng các app", role: .destructive) { run { try await host.repairInput(device.id); sim.inputBlocked = nil } }
        } message: { Text("Thường do Device Hub của Xcode đang mở. SpringBoard của simulator sẽ khởi động lại và mọi app đang mở trong đó sẽ bị đóng.") }
    }

    private func fit(_ s: CGSize, in box: CGSize) -> CGSize {
        let k = min(box.width / s.width, box.height / s.height)
        return CGSize(width: s.width * k, height: s.height * k)
    }
    private var hud: some View {
        Text("\(sim.fps) khung/s  ·  CPU \(stats.map { String(format: "%.0f%%", $0.cpu) } ?? "–")  ·  RAM \(stats.map { "\($0.memoryMB) MB" } ?? "–")")
            .font(.caption.monospacedDigit()).padding(.horizontal, 12).padding(.vertical, 6).background(.regularMaterial, in: Capsule())
            .allowsHitTesting(false)
    }
    private func floating(_ box: CGSize) -> some View {
        Button { panel = true } label: {
            Group { if busy { ProgressView() } else { Image(systemName: "wrench.and.screwdriver").font(.title3) } }
                .frame(width: 52, height: 52).background(.regularMaterial, in: Circle())
        }
        .accessibilityLabel("Công cụ")
        .position(buttonAt ?? CGPoint(x: box.width - 36, y: box.height * 0.62))
        .highPriorityGesture(DragGesture(minimumDistance: 8, coordinateSpace: .named("screen")).onChanged { g in
            buttonAt = CGPoint(x: min(max(g.location.x, 28), box.width - 28), y: min(max(g.location.y, 28), box.height - 28))
        })
        .coordinateSpace(name: "screen")
    }

    private var tools: some View {
        NavigationStack {
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 84), spacing: 12)], spacing: 16) {
                    tool("Màn hình chính", "house") { sim.button("home") }
                    tool("Đa nhiệm", "square.on.square") { sim.button("app_switcher") }
                    tool("Khoá", "lock") { sim.button("lock") }
                    tool("Xoay", "rotate.right") { sim.rotate() }
                    tool("Bàn phím", "keyboard") { typing = true }
                    tool("Mở app", "square.grid.2x2") { showApps = true }
                    tool("Chụp ảnh", "camera") { run { shared = Shared(items: [try await capture()]) } }
                    tool(recordingSince == nil ? "Quay" : "Dừng quay", recordingSince == nil ? "record.circle" : "stop.circle", on: recordingSince != nil, color: .red) { record() }
                    tool("Log", "text.alignleft") { showLogs = true }
                    tool("Khoanh bug", "viewfinder") { run { marking = BugDraft(image: try await capture()) } }
                    tool("Báo bug", "ladybug") { run { draft = BugDraft(image: try await capture()) } }
                    tool("Thước đo", "ruler", on: measure == .ruler) { toggle(.ruler) }
                    tool("Mã màu", "eyedropper", on: measure == .color) { toggle(.color) }
                    tool("Lưới 8 pt", "grid", on: measure == .grid) { toggle(.grid) }
                    tool("CPU / RAM", "speedometer", on: showStats) { showStats.toggle() }
                    tool("Sửa cảm ứng", "hand.tap") { confirmRepair = true }
                }.padding()
            }
            .navigationTitle(device.name).navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) { Button("Thoát") { panel = false; dismiss() } }
                ToolbarItem(placement: .topBarTrailing) { Button("Xong") { panel = false } }
            }
        }
    }
    private func tool(_ title: String, _ icon: String, on: Bool = false, color: Color = .accentColor, _ f: @escaping () -> Void) -> some View {
        Button {
            panel = false
            // Đợi bảng đóng xong mới mở được bảng khác.
            Task { try? await Task.sleep(for: .milliseconds(450)); f() }
        } label: {
            VStack(spacing: 6) {
                Image(systemName: icon).font(.title2).frame(width: 56, height: 56)
                    .background(on ? AnyShapeStyle(color) : AnyShapeStyle(.quaternary), in: RoundedRectangle(cornerRadius: 14))
                    .foregroundStyle(on ? Color.white : Color.primary)
                Text(title).font(.caption).lineLimit(2).multilineTextAlignment(.center)
            }.frame(maxWidth: .infinity, alignment: .top).contentShape(Rectangle())
        }.buttonStyle(.plain)
    }
    private func toggle(_ m: MeasureMode) { measure = measure == m ? nil : m }
    private func capture() async throws -> UIImage {
        guard let img = UIImage(data: try await host.screenshot(device.id)) else { throw APIError(message: "Ảnh chụp bị hỏng") }
        return img.turned(sim.rotation)
    }
    private func record() {
        run {
            if recordingSince == nil {
                try await host.startRecording(device.id)
                recordingSince = .now
            } else {
                recordingSince = nil
                shared = Shared(items: [try await host.stopRecording(device.id)])
            }
        }
    }
    private func run(_ f: @escaping () async throws -> Void) {
        busy = true
        Task {
            defer { busy = false }
            do { try await f() } catch { message = error.localizedDescription }
        }
    }
}

extension UIImage {
    func turned(_ degrees: Double) -> UIImage {
        guard degrees != 0 else { return self }
        let out = abs(degrees) == 90 ? CGSize(width: size.height, height: size.width) : size
        let f = UIGraphicsImageRendererFormat()
        f.scale = scale
        return UIGraphicsImageRenderer(size: out, format: f).image { c in
            c.cgContext.translateBy(x: out.width / 2, y: out.height / 2)
            c.cgContext.rotate(by: degrees * .pi / 180)
            draw(in: CGRect(x: -size.width / 2, y: -size.height / 2, width: size.width, height: size.height))
        }
    }
}
