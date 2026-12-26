import PencilKit
import SwiftUI

// MARK: Đo

enum MeasureMode: Hashable { case ruler, color, grid }

/// Lớp đo nằm trên hình trực tiếp. Mọi số đo tính bằng point (iOS) hoặc dp (Android).
struct MeasureOverlay: View {
    @ObservedObject var sim: SimSession
    let mode: MeasureMode
    @State private var a = CGPoint(x: 0.25, y: 0.4)
    @State private var b = CGPoint(x: 0.75, y: 0.5)
    @State private var spot = CGPoint(x: 0.5, y: 0.5)
    @State private var sampler: PixelSampler?

    private var points: CGSize { CGSize(width: sim.displaySize.width / sim.scale, height: sim.displaySize.height / sim.scale) }

    var body: some View {
        GeometryReader { g in
            switch mode {
            case .grid:
                Canvas { c, size in
                    let step = size.width / points.width * 8
                    var fine = Path(), bold = Path()
                    for i in 0...Int(size.width / step) { let x = CGFloat(i) * step; let l = Path { $0.move(to: .init(x: x, y: 0)); $0.addLine(to: .init(x: x, y: size.height)) }; i % 5 == 0 ? bold.addPath(l) : fine.addPath(l) }
                    for i in 0...Int(size.height / step) { let y = CGFloat(i) * step; let l = Path { $0.move(to: .init(x: 0, y: y)); $0.addLine(to: .init(x: size.width, y: y)) }; i % 5 == 0 ? bold.addPath(l) : fine.addPath(l) }
                    c.stroke(fine, with: .color(.red.opacity(0.25)), lineWidth: 0.5)
                    c.stroke(bold, with: .color(.red.opacity(0.6)), lineWidth: 0.7)
                }.allowsHitTesting(false)
            case .ruler: ruler(g.size)
            case .color: picker(g.size)
            }
        }
        .coordinateSpace(name: "measure")
    }

    private func at(_ p: CGPoint, _ s: CGSize) -> CGPoint { CGPoint(x: p.x * s.width, y: p.y * s.height) }
    private func unit(_ p: CGPoint, _ s: CGSize) -> CGPoint { CGPoint(x: min(max(p.x / s.width, 0), 1), y: min(max(p.y / s.height, 0), 1)) }

    private func ruler(_ s: CGSize) -> some View {
        let p = at(a, s), q = at(b, s)
        let w = abs(a.x - b.x) * points.width, h = abs(a.y - b.y) * points.height
        return ZStack {
            Rectangle().stroke(.red, lineWidth: 1).background(Color.red.opacity(0.08))
                .frame(width: max(abs(p.x - q.x), 1), height: max(abs(p.y - q.y), 1)).position(x: (p.x + q.x) / 2, y: (p.y + q.y) / 2)
                .allowsHitTesting(false)
            Path { $0.move(to: p); $0.addLine(to: q) }.stroke(.red, style: .init(lineWidth: 1, dash: [4, 3])).allowsHitTesting(false)
            handle(p) { a = unit($0, s) }
            handle(q) { b = unit($0, s) }
            label(String(localized: "\(w, specifier: "%.1f") × \(h, specifier: "%.1f"), chéo \(hypot(w, h), specifier: "%.1f")") + " " + sim.unitName).position(x: s.width / 2, y: tagY(min(p.y, q.y), s))
        }
    }
    private func tagY(_ y: CGFloat, _ s: CGSize) -> CGFloat { y > 90 ? y - 40 : min(y + 120, s.height - 30) }
    private func handle(_ p: CGPoint, _ move: @escaping (CGPoint) -> Void) -> some View {
        ZStack {
            Circle().stroke(.red, lineWidth: 2).frame(width: 26, height: 26)
            Circle().fill(.red).frame(width: 3, height: 3)
        }
        .frame(width: 48, height: 48).contentShape(Circle()).position(p)
        .gesture(DragGesture(minimumDistance: 0, coordinateSpace: .named("measure")).onChanged { move($0.location) })
    }
    private func label(_ t: String) -> some View {
        Text(verbatim: t).font(.footnote.monospacedDigit().bold()).padding(.horizontal, 14).padding(.vertical, 8)
            .floatingSurface(Capsule()).fixedSize().allowsHitTesting(false)
    }

    private func picker(_ s: CGSize) -> some View {
        let p = at(spot, s), hex = sampler?.hex(at: spot)
        return ZStack {
            // Chạm để lấy ảnh mới, kéo để dò màu trên ảnh đó.
            Color.clear.contentShape(Rectangle()).gesture(DragGesture(minimumDistance: 0, coordinateSpace: .named("measure"))
                .onChanged { g in
                    if g.translation == .zero { Task { await grab() } }
                    spot = unit(g.location, s)
                })
            Circle().stroke(.white, lineWidth: 3).background(Circle().stroke(.black, lineWidth: 5)).frame(width: 22, height: 22).position(p).allowsHitTesting(false)
            HStack(spacing: 8) {
                RoundedRectangle(cornerRadius: 5).fill(sampler?.color(at: spot) ?? .clear).stroke(.secondary, lineWidth: 1).frame(width: 26, height: 26)
                Text(hex ?? String(localized: "Đang lấy màu…")).font(.callout.monospaced().bold())
                if let hex { Button("Sao chép", systemImage: "doc.on.doc") { UIPasteboard.general.string = hex }.labelStyle(.iconOnly) }
            }
            .padding(.horizontal, 14).padding(.vertical, 10).floatingSurface(Capsule()).position(x: s.width / 2, y: tagY(p.y, s))
        }
        .task { await grab() }
    }
    private func grab() async {
        guard let d = try? await sim.host.screenshot(sim.udid), let i = UIImage(data: d)?.turned(sim.rotation) else { return }
        sampler = PixelSampler(i)
    }
}

final class PixelSampler {
    private let w: Int, h: Int
    private var px: [UInt8]
    init?(_ image: UIImage) {
        guard let cg = image.cgImage else { return nil }
        w = cg.width; h = cg.height
        px = [UInt8](repeating: 0, count: w * h * 4)
        let ok = px.withUnsafeMutableBytes { buf -> Bool in
            guard let c = CGContext(data: buf.baseAddress, width: cg.width, height: cg.height, bitsPerComponent: 8, bytesPerRow: cg.width * 4,
                                    space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            c.draw(cg, in: CGRect(x: 0, y: 0, width: cg.width, height: cg.height))
            return true
        }
        if !ok { return nil }
    }
    private func rgb(_ p: CGPoint) -> (UInt8, UInt8, UInt8) {
        let x = min(max(Int(p.x * CGFloat(w)), 0), w - 1), y = min(max(Int(p.y * CGFloat(h)), 0), h - 1), i = (y * w + x) * 4
        return (px[i], px[i + 1], px[i + 2])
    }
    func hex(at p: CGPoint) -> String { let c = rgb(p); return String(format: "#%02X%02X%02X", c.0, c.1, c.2) }
    func color(at p: CGPoint) -> Color { let c = rgb(p); return Color(.sRGB, red: Double(c.0) / 255, green: Double(c.1) / 255, blue: Double(c.2) / 255) }
}

// MARK: Gõ chữ

/// Hai cách nhập: bật bàn phím của chính máy ảo rồi gõ trên đó, hoặc gõ bằng iPhone rồi gửi sang.
struct TypeSheet: View {
    @ObservedObject var sim: SimSession
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var error: String?
    @State private var sending = false
    @State private var keyboard: Bool? // nil: chưa biết

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Toggle("Bàn phím của máy ảo", isOn: Binding { keyboard ?? false } set: { setKeyboard($0) }).disabled(keyboard == nil || sending)
                } footer: { Text("Bật rồi chạm vào ô nhập trên máy ảo để gõ.") }
                Section {
                    HStack(alignment: .bottom) {
                        TextField("Gõ ở đây rồi gửi sang", text: $text, axis: .vertical).lineLimit(1...3).frame(minHeight: 32)
                        Button("Gửi", systemImage: "arrow.up.circle.fill", action: submit).labelStyle(.iconOnly).font(.title).disabled(text.isEmpty || sending)
                    }
                    HStack(spacing: 10) {
                        Button { sim.key(0x2a) } label: { Label("Xoá", systemImage: "delete.left").frame(maxWidth: .infinity) }.buttonRepeatBehavior(.enabled) // giữ để xoá liên tục
                        Button { sim.key(0x28) } label: { Label("Return", systemImage: "return").frame(maxWidth: .infinity) }
                    }.buttonStyle(.bordered).controlSize(.large)
                } footer: { if let error { Text(error).foregroundStyle(.red) } }
            }
            .buttonStyle(.borderless).contentMargins(.top, 8, for: .scrollContent)
            .navigationTitle("Nhập chữ").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .topBarTrailing) { CloseButton() } }
        }
        .presentationDetents([.height(330)]).presentationBackgroundInteraction(.enabled).presentationBackground(Color(.systemGroupedBackground))
        .task {
            do { keyboard = try await sim.host.keyboard(sim.udid); error = nil }
            catch { if !Task.isCancelled { self.error = error.localizedDescription } } // bảng dựng lại thì lần tải cũ bị huỷ, không phải lỗi
        }
    }

    private func setKeyboard(_ on: Bool) {
        let old = keyboard
        keyboard = on
        sending = true
        Task {
            defer { sending = false }
            do {
                keyboard = try await sim.host.setKeyboard(sim.udid, on)
                error = nil
                if on { dismiss() } // nhường chỗ để gõ ngay trên máy ảo
            } catch { keyboard = old; self.error = error.localizedDescription }
        }
    }
    private func submit() {
        sending = true
        Task {
            defer { sending = false }
            do { try await sim.paste(text); text = ""; error = nil } catch { self.error = error.localizedDescription }
        }
    }
}

// MARK: App và liên kết

struct AppsView: View {
    let host: Host, udid: String
    @Environment(\.dismiss) private var dismiss
    @State private var apps: [SimApp]?
    @State private var link = ""
    @State private var search = ""
    @State private var offline: String?
    @State private var failure: String?

    private var shown: [SimApp] {
        (apps ?? []).filter { search.isEmpty || $0.name.localizedCaseInsensitiveContains(search) || $0.bundleId.localizedCaseInsensitiveContains(search) }
    }

    var body: some View {
        NavigationStack {
            List {
                Section("Liên kết") {
                    HStack {
                        TextField(text: $link) { Text(verbatim: "https://… / myapp://…") }
                            .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled().submitLabel(.go).onSubmit(openLink)
                        Button("Mở", action: openLink).disabled(link.isEmpty)
                    }
                }
                Section {
                    if let offline { Label(offline, systemImage: "exclamationmark.triangle").foregroundStyle(.secondary) }
                    else if apps == nil { HStack { Spacer(); ProgressView(); Spacer() } }
                    else if shown.isEmpty { Text(search.isEmpty ? "Máy ảo này chưa cài app nào." : "Không tìm thấy app nào.").foregroundStyle(.secondary) }
                    ForEach(shown) { a in
                        Button { act { try await host.launch(udid, a.bundleId) } } label: {
                            VStack(alignment: .leading, spacing: 2) { Text(a.name); Text(a.bundleId).font(.footnote).foregroundStyle(.secondary) }
                        }.tint(.primary)
                    }
                } header: { Text("App đã cài") } footer: { if !shown.isEmpty { Text("App đang chạy sẽ được mở lại từ đầu.") } }
            }
            .searchable(text: $search, prompt: "Tìm app")
            .navigationTitle("Mở app").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .topBarTrailing) { CloseButton() } }
            .errorAlert("Không mở được", $failure)
            .task { do { apps = try await host.apps(udid) } catch { if !Task.isCancelled { offline = error.localizedDescription } } }
        }
    }
    private func openLink() { act { try await host.openURL(udid, link) } }
    private func act(_ f: @escaping () async throws -> Void) {
        Task { do { try await f(); dismiss() } catch { failure = error.localizedDescription } }
    }
}

// MARK: Log

struct LogLine: Identifiable { let id: Int; let t: String, l: String, s: String, m: String }

struct LogView: View {
    let host: Host, udid: String
    @Environment(\.dismiss) private var dismiss
    @State private var lines: [LogLine] = []
    @State private var app = ""
    @State private var search = ""
    @State private var errorsOnly = false
    @State private var paused = false
    @State private var error: String?
    @State private var shared: Shared?

    private final class Pending { var lines: [LogLine] = [] }
    @State private var pending = Pending()
    private struct Wire: Decodable { let app: String?, error: String?, t: String?, l: String?, s: String?, m: String? }
    private var shown: [LogLine] {
        lines.filter { (!errorsOnly || $0.l == "Error" || $0.l == "Fault") && (search.isEmpty || $0.m.localizedCaseInsensitiveContains(search) || $0.s.localizedCaseInsensitiveContains(search)) }
    }

    var body: some View {
        NavigationStack {
            ScrollViewReader { proxy in
                List(shown) { e in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: "\(e.t)  \(e.l)  \(e.s)").foregroundStyle(e.l == "Error" || e.l == "Fault" ? .red : .secondary)
                        Text(verbatim: e.m).textSelection(.enabled)
                    }.font(.caption2.monospaced()).id(e.id)
                }
                .listStyle(.plain)
                .overlay {
                    if let error { ContentUnavailableView { Label(error, systemImage: "exclamationmark.triangle") } }
                    else if shown.isEmpty { ContentUnavailableView("Chưa có log", systemImage: "text.alignleft", description: Text("Thao tác trong app để log hiện ra. print() không vào đây, hãy dùng Logger hoặc NSLog.")) }
                }
                .onChange(of: lines.last?.id) { if !paused, let id = shown.last?.id { proxy.scrollTo(id, anchor: .bottom) } }
            }
            .searchable(text: $search, prompt: "Lọc log")
            .navigationTitle(Text(verbatim: app.isEmpty ? "Log" : app)).navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) { CloseButton() }
                ToolbarItemGroup(placement: .bottomBar) {
                    Toggle("Chỉ hiện lỗi", systemImage: "exclamationmark.triangle", isOn: $errorsOnly)
                    Spacer()
                    Button(paused ? "Tiếp tục" : "Tạm dừng", systemImage: paused ? "play" : "pause") { paused.toggle() }
                    Spacer()
                    Button("Xoá log", systemImage: "trash") { lines = [] }
                    Spacer()
                    Button("Chia sẻ", systemImage: "square.and.arrow.up") { share() }.disabled(shown.isEmpty)
                }
            }
            .sheet(item: $shared) { ShareSheet(items: $0.items) }
        }
        .task { await stream() }
    }
    private func share() {
        let u = FileManager.default.temporaryDirectory.appending(path: "simulator-log.txt")
        try? shown.map { "\($0.t) [\($0.l)] \($0.s) \($0.m)" }.joined(separator: "\n").write(to: u, atomically: true, encoding: .utf8)
        shared = Shared(items: [u])
    }
    @MainActor private func stream() async {
        let ws = host.socket("/rs/logs?device=\(udid)")
        ws.resume()
        await withTaskCancellationHandler {
            var n = 0
            // Gom lại để log dồn dập không làm giật giao diện.
            let flusher = Task { @MainActor in
                while !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(150))
                    if !pending.lines.isEmpty {
                        lines = Array((lines + pending.lines).suffix(2000))
                        pending.lines = []
                    }
                }
            }
            defer { flusher.cancel() }
            do {
                while !Task.isCancelled {
                    let msg = try await ws.receive()
                    guard case .string(let s) = msg, let w = try? JSONDecoder().decode(Wire.self, from: Data(s.utf8)) else { continue }
                    if let e = w.error { error = APIError(message: e).localizedDescription; return }
                    if let a = w.app { app = a; continue }
                    if paused { continue }
                    n += 1
                    pending.lines.append(LogLine(id: n, t: w.t ?? "", l: w.l ?? "", s: w.s ?? "", m: w.m ?? ""))
                }
            } catch { if !Task.isCancelled { self.error = String(localized: "Mất kết nối log. Đóng rồi mở lại.") } }
        } onCancel: { ws.cancel(with: .goingAway, reason: nil) }
    }
}

// MARK: Báo bug

struct Annotator: UIViewRepresentable {
    let canvas: PKCanvasView
    func makeUIView(context: Context) -> PKCanvasView {
        canvas.drawingPolicy = .anyInput
        canvas.tool = PKInkingTool(.pen, color: .red, width: 5)
        canvas.backgroundColor = .clear
        canvas.isOpaque = false
        canvas.isScrollEnabled = false
        canvas.overrideUserInterfaceStyle = .light
        return canvas
    }
    func updateUIView(_ v: PKCanvasView, context: Context) {}
}

struct BugView: View {
    let host: Host, udid: String, image: UIImage
    @Environment(\.dismiss) private var dismiss
    @State private var canvas = PKCanvasView()
    @State private var title = ""
    @State private var note = ""
    @State private var sending = false
    @State private var error: String?
    @State private var done: BugResult?
    @State private var final: Data?
    @State private var shared: Shared?

    var body: some View {
        NavigationStack {
            Form {
                if let done {
                    Section {
                        Label("Đã lưu trên máy Mac", systemImage: "checkmark.circle.fill").foregroundStyle(.green)
                        Text(done.path).font(.caption.monospaced()).textSelection(.enabled)
                        Button("Chia sẻ báo cáo", systemImage: "square.and.arrow.up") { share(done) }
                    }
                } else {
                    Section("Mô tả") {
                        TextField("Tiêu đề", text: $title)
                        TextField("Các bước gặp lỗi, kết quả mong đợi…", text: $note, axis: .vertical).lineLimit(3...8)
                    }
                    Section {
                        Image(uiImage: image).resizable().scaledToFit().overlay(Annotator(canvas: canvas)).frame(maxWidth: .infinity).frame(maxHeight: 480)
                        Button("Xoá nét vẽ", systemImage: "eraser") { canvas.drawing = PKDrawing() }
                    } header: { Text("Ảnh chụp, vẽ lên để chỉ chỗ lỗi") } footer: { Text("Báo cáo kèm log 2 phút gần nhất, file crash nếu có, phiên bản app và máy ảo.") }
                }
            }
            .errorAlert("Chưa lưu được báo cáo", $error)
            .navigationTitle("Báo bug").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { CloseButton() }
                if done == nil {
                    ToolbarItem(placement: .confirmationAction) {
                        if sending { ProgressView() } else { Button("Lưu") { submit() }.disabled(title.trimmingCharacters(in: .whitespaces).isEmpty) }
                    }
                }
            }
            .sheet(item: $shared) { ShareSheet(items: $0.items) }
        }
    }
    private func composed() -> Data? {
        let f = UIGraphicsImageRendererFormat()
        f.scale = image.scale
        let r = CGRect(origin: .zero, size: image.size)
        return UIGraphicsImageRenderer(size: r.size, format: f).image { _ in
            image.draw(in: r)
            let b = canvas.bounds
            if b.width > 0 { canvas.drawing.image(from: b, scale: image.size.width / b.width).draw(in: r) }
        }.jpegData(compressionQuality: 0.85)
    }
    private func submit() {
        sending = true
        final = composed()
        Task {
            defer { sending = false }
            do { done = try await host.reportBug(udid, title: title, note: note, jpeg: final) } catch { self.error = error.localizedDescription }
        }
    }
    private func share(_ r: BugResult) {
        shared = Shared(items: r.shareItems(image: final))
    }
}
