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

struct BugDraft: Identifiable { let id = UUID(); let image: UIImage }

struct SimulatorScreen: View {
    let host: Host, device: Simulator
    @StateObject private var sim: SimSession
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase

    enum Route: Identifiable {
        case typing, logs, apps, history, bug(UIImage), share([Any])
        var id: String {
            switch self { case .typing: "typing"; case .logs: "logs"; case .apps: "apps"; case .history: "history"; case .bug: "bug"; case .share: "share" }
        }
    }
    @State private var panel = false
    @State private var afterPanel: (() -> Void)? // việc làm sau khi bảng công cụ đóng hẳn
    @State private var route: Route?
    @State private var measure: MeasureMode?
    @State private var showStats = false
    @State private var stats: Stats?
    @State private var recordingSince: Date?
    @State private var busy = false
    @State private var marking: BugDraft?
    @State private var message: String?
    @State private var hideWarning = false
    @State private var confirmRepair = false
    // Nút công cụ bám mép trái hoặc phải; lưu theo tỉ lệ để xoay máy không bị rơi ra ngoài.
    @AppStorage("toolsOnLeft") private var onLeft = false
    @AppStorage("toolsHeight") private var height = 0.62
    @State private var dragging: CGPoint?

    init(host: Host, sim s: Simulator) {
        self.host = host
        device = s
        _sim = StateObject(wrappedValue: SimSession(host: host, udid: s.id))
    }

    var body: some View {
        GeometryReader { geo in
            let size = fit(sim.displaySize, in: geo.size), landscape = geo.size.width > geo.size.height
            ZStack {
                Color.black.ignoresSafeArea()
                SimCanvas(sim: sim)
                    .frame(width: size.width, height: size.height)
                    .overlay { if marking == nil, let measure { MeasureOverlay(sim: sim, mode: measure).id(measure) } }
                    .overlay {
                        if let m = marking {
                            MarkOverlay(host: host, udid: device.id, image: m.image,
                                        points: CGSize(width: sim.displaySize.width / sim.scale, height: sim.displaySize.height / sim.scale), unitName: sim.unitName) { marking = nil }.id(m.id)
                        }
                    }
                    .position(x: geo.size.width / 2, y: geo.size.height / 2)
                if sim.status != .live {
                    HStack(spacing: 10) {
                        ProgressView()
                        Text(sim.status == .connecting ? "Đang mở máy ảo…" : "Mất kết nối, đang nối lại…")
                    }.padding(.horizontal, 18).padding(.vertical, 12).floatingSurface(Capsule())
                }
                VStack(spacing: 8) {
                    if sim.inputBlocked != nil, !hideWarning { warning }
                    if recordingSince != nil { recordingPill }
                    if showStats { hud }
                    Spacer()
                    if measure != nil, marking == nil { measureBar }
                }.padding(.top, landscape ? 12 : 64).padding(.bottom, 28).padding(.horizontal, 12)
                if marking == nil { toolsButton(geo.size) }
            }
            .coordinateSpace(name: "screen")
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
        .sheet(isPresented: $panel, onDismiss: { afterPanel?(); afterPanel = nil }) {
            tools.presentationDetents([.medium, .large]).presentationBackgroundInteraction(.enabled(upThrough: .medium))
                .presentationBackground(Color(.systemGroupedBackground)) // nền kính khó đọc khi app phía sau nhiều màu
        }
        .sheet(item: $route) { r in
            switch r {
            case .typing: TypeSheet(sim: sim)
            case .logs: LogView(host: host, udid: device.id)
            case .apps: AppsView(host: host, udid: device.id)
            case .history:
                NavigationStack { BugHistoryView(host: host).toolbar { ToolbarItem(placement: .topBarLeading) { CloseButton() } } }
            case .bug(let image): BugView(host: host, udid: device.id, image: image)
            case .share(let items): ShareSheet(items: items).presentationDetents([.medium, .large]).ignoresSafeArea()
            }
        }
        .errorAlert("Không thực hiện được", $message)
        .alert("Sửa cảm ứng?", isPresented: $confirmRepair) {
            Button("Huỷ", role: .cancel) {}
            Button("Sửa", role: .destructive) { run { try await host.repairInput(device.id); sim.inputBlocked = nil } }
        } message: { Text("Lỗi này thường do Device Hub của Xcode đang mở. Mọi app đang chạy trong máy ảo sẽ bị đóng.") }
    }

    private func fit(_ s: CGSize, in box: CGSize) -> CGSize {
        let k = min(box.width / s.width, box.height / s.height)
        return CGSize(width: s.width * k, height: s.height * k)
    }

    // MARK: Phần nổi trên hình

    private var warning: some View {
        HStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
            Text("Nút hoặc cảm ứng có thể không ăn").font(.subheadline).frame(maxWidth: .infinity, alignment: .leading)
            Button("Sửa") { confirmRepair = true }.font(.subheadline.bold())
            Button("Ẩn", systemImage: "xmark") { hideWarning = true }.labelStyle(.iconOnly).foregroundStyle(.secondary)
        }
        .padding(.horizontal, 16).frame(minHeight: 48).frame(maxWidth: 440).floatingSurface(RoundedRectangle(cornerRadius: 24, style: .continuous))
    }
    private var recordingPill: some View {
        Button(action: record) {
            HStack(spacing: 8) {
                Image(systemName: "stop.fill").font(.caption)
                if let t = recordingSince { Text(t, style: .timer).monospacedDigit() }
            }
            .font(.subheadline.weight(.semibold)).foregroundStyle(.white).padding(.horizontal, 16).frame(minHeight: 36).background(.red, in: Capsule())
            .frame(minHeight: 44).contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityLabel("Dừng quay")
    }
    private var hud: some View {
        HStack(spacing: 14) {
            metric("FPS", "\(sim.fps)")
            metric("CPU", stats.map { String(format: "%.0f%%", $0.cpu) } ?? "–")
            metric("RAM", stats.map { "\($0.memoryMB) MB" } ?? "–")
        }
        .padding(.horizontal, 16).padding(.vertical, 8).floatingSurface(Capsule()).allowsHitTesting(false)
    }
    private func metric(_ name: String, _ value: String) -> some View {
        HStack(spacing: 4) {
            Text(verbatim: name).foregroundStyle(.secondary)
            Text(verbatim: value).fontWeight(.semibold)
        }.font(.caption.monospacedDigit())
    }
    private var measureBar: some View {
        HStack(spacing: 8) {
            Picker("Công cụ đo", selection: Binding { measure ?? .ruler } set: { measure = $0 }) {
                Text("Thước").tag(MeasureMode.ruler)
                Text("Màu").tag(MeasureMode.color)
                Text("Lưới").tag(MeasureMode.grid)
            }.pickerStyle(.segmented).frame(maxWidth: 240)
            Button("Tắt công cụ đo", systemImage: "xmark") { measure = nil }.labelStyle(.iconOnly).font(.body.weight(.semibold)).frame(width: 44, height: 44).contentShape(Circle())
        }
        .buttonStyle(.plain).padding(.leading, 12).padding(.trailing, 4).padding(.vertical, 4).floatingSurface(Capsule())
    }
    private func toolsButton(_ box: CGSize) -> some View {
        let rest = CGPoint(x: onLeft ? 38 : box.width - 38, y: min(max(height * box.height, 90), box.height - 90))
        return Button { panel = true } label: {
            Group { if busy { ProgressView() } else { Image(systemName: "wrench.and.screwdriver").font(.title3) } }
                .frame(width: 52, height: 52).contentShape(Circle()).floatingSurface(Circle(), interactive: true)
        }
        .buttonStyle(.plain).accessibilityLabel("Công cụ")
        .position(dragging ?? rest)
        .highPriorityGesture(DragGesture(minimumDistance: 8, coordinateSpace: .named("screen"))
            .onChanged { dragging = $0.location }
            .onEnded { g in
                withAnimation(.spring(duration: 0.35)) {
                    onLeft = g.location.x < box.width / 2
                    height = g.location.y / box.height
                    dragging = nil
                }
            })
    }

    // MARK: Bảng công cụ

    private var tools: some View {
        NavigationStack {
            List {
                Section {
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 10), count: 4), spacing: 14) {
                        // Nút của máy: bảng vẫn mở để bấm tiếp.
                        if device.isAndroid { tile("Quay lại", "chevron.backward") { sim.button("back") } }
                        tile("Home", "house") { sim.button("home") }
                        tile("Đa nhiệm", "square.on.square") { sim.button("app_switcher") }
                        if !device.isAndroid { tile("Khoá", "lock") { sim.button("lock") } }
                        tile("Xoay", "rotate.right") { sim.rotate() }
                        tile("Bàn phím", "keyboard") { close { route = .typing } }
                        tile("Chụp", "camera") { close { run { route = .share([try await capture()]) } } }
                        tile(recordingSince == nil ? "Quay" : "Dừng", recordingSince == nil ? "record.circle" : "stop.fill", on: recordingSince != nil) { close(then: record) }
                        tile("Khoanh lỗi", "viewfinder") { close { run { marking = BugDraft(image: try await capture()) } } }
                    }
                }.listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
                Section {
                    row("Mở app hoặc liên kết", "square.grid.2x2") { route = .apps }
                    row("Xem log", "text.alignleft") { route = .logs }
                    row("Báo bug", "ladybug") { run { route = .bug(try await capture()) } }
                    row("Lịch sử bug", "clock.arrow.circlepath") { route = .history }
                }
                Section("Đo") {
                    row("Thước đo", "ruler") { measure = .ruler }
                    row("Mã màu", "eyedropper") { measure = .color }
                    row(device.isAndroid ? "Lưới 8 dp" : "Lưới 8 pt", "grid") { measure = .grid }
                    Toggle(isOn: $showStats) { RowLabel("Khung hình, CPU và RAM", "speedometer") }
                }
                if device.isAndroid {
                    Section { Button { sim.button("lock") } label: { RowLabel("Khoá hoặc mở màn hình", "lock") } }
                } else {
                    Section {
                        row("Sửa cảm ứng", "hand.tap") { confirmRepair = true }
                    } footer: { Text("Dùng khi chạm hoặc bấm nút mà máy ảo không phản hồi.") }
                }
            }
            .contentMargins(.top, 8, for: .scrollContent)
            .navigationTitle(device.name).navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) { Button("Thoát") { close { dismiss() } } }
                ToolbarItem(placement: .topBarTrailing) { CloseButton() }
            }
        }
    }
    private func close(then f: @escaping () -> Void) {
        afterPanel = f
        panel = false
    }
    private func row(_ title: LocalizedStringKey, _ icon: String, _ f: @escaping () -> Void) -> some View {
        Button { close(then: f) } label: { RowLabel(title, icon) }
    }
    private func tile(_ title: LocalizedStringKey, _ icon: String, on: Bool = false, _ f: @escaping () -> Void) -> some View {
        Button(action: f) {
            VStack(spacing: 6) {
                Image(systemName: icon).font(.title3).frame(maxWidth: .infinity, minHeight: 52)
                    .foregroundStyle(on ? AnyShapeStyle(.white) : AnyShapeStyle(.tint))
                    .background(on ? AnyShapeStyle(.red) : AnyShapeStyle(Color(.secondarySystemGroupedBackground)), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                Text(title).font(.caption).foregroundStyle(Color.primary).lineLimit(1).minimumScaleFactor(0.8)
            }.contentShape(Rectangle())
        }.buttonStyle(.borderless)
    }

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
                route = .share([try await host.stopRecording(device.id)])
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
