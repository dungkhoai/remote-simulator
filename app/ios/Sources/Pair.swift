import AVFoundation
import SwiftUI

struct PairView: View {
    let cancellable: Bool
    let onPair: (Pairing) -> Void
    @State private var camera = QRScanner.Access.ready
    @State private var invalid = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 24) {
                    VStack(alignment: .leading, spacing: 12) {
                        step(1, Text("Trên máy Mac, mở Terminal và chạy \(Text(verbatim: "remote\u{2011}simulator").font(.callout.monospaced().bold()))"))
                        step(2, Text("Quét mã QR hiện ra trong Terminal"))
                    }.frame(maxWidth: .infinity, alignment: .leading)

                    ZStack {
                        QRScanner(onAccess: { camera = $0 }, onCode: handle)
                        switch camera {
                        case .ready: EmptyView()
                        case .denied:
                            ContentUnavailableView {
                                Label("Chưa được dùng camera", systemImage: "camera")
                            } description: { Text("Cho phép camera trong Cài đặt để quét mã.") } actions: {
                                Button("Mở Cài đặt") { UIApplication.shared.open(URL(string: UIApplication.openSettingsURLString)!) }.buttonStyle(.borderedProminent)
                            }
                        case .missing: ContentUnavailableView("Không có camera", systemImage: "camera", description: Text("Hãy dán liên kết ghép nối."))
                        }
                    }
                    .aspectRatio(1, contentMode: .fit).frame(maxWidth: 420)
                    .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))

                    VStack(spacing: 10) {
                        if invalid { Label("Đây không phải mã của Remote Simulator.", systemImage: "exclamationmark.circle").foregroundStyle(.red).font(.subheadline) }
                        PasteButton(payloadType: String.self) { s in Task { @MainActor in handle(s.first ?? "") } }.buttonBorderShape(.capsule)
                        Text("Hoặc dán liên kết ghép nối").font(.footnote).foregroundStyle(.secondary)
                        GuideLink { Text("Cách dùng") }.font(.subheadline).padding(.top, 8)
                    }
                }.padding()
            }
            .navigationTitle("Thêm máy Mac").navigationBarTitleDisplayMode(cancellable ? .inline : .large)
            .toolbar { if cancellable { ToolbarItem(placement: .cancellationAction) { CloseButton() } } }
        }
    }
    private func step(_ n: Int, _ text: Text) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text(verbatim: "\(n)").font(.subheadline.bold()).foregroundStyle(.white).frame(width: 26, height: 26).background(.tint, in: Circle())
            text
        }.accessibilityElement(children: .combine)
    }
    private func handle(_ s: String) {
        if let p = Pairing(link: s) { invalid = false; onPair(p) } else { invalid = true }
    }
}

struct QRScanner: UIViewRepresentable {
    enum Access { case ready, denied, missing }
    let onAccess: (Access) -> Void, onCode: (String) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(onAccess, onCode) }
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
        let session = AVCaptureSession(), queue = DispatchQueue(label: "qr")
        private let onAccess: (Access) -> Void, onCode: (String) -> Void
        private var last = "", seen = Date.distantPast
        init(_ a: @escaping (Access) -> Void, _ c: @escaping (String) -> Void) { onAccess = a; onCode = c }

        func start() {
            Task { @MainActor in
                guard await AVCaptureDevice.requestAccess(for: .video) else { return onAccess(.denied) }
                guard let cam = AVCaptureDevice.default(for: .video), let input = try? AVCaptureDeviceInput(device: cam), session.canAddInput(input) else { return onAccess(.missing) }
                let out = AVCaptureMetadataOutput()
                session.addInput(input)
                session.addOutput(out)
                out.setMetadataObjectsDelegate(self, queue: .main)
                out.metadataObjectTypes = [.qr]
                queue.async { [self] in session.startRunning() }
            }
        }
        func metadataOutput(_ o: AVCaptureMetadataOutput, didOutput objs: [AVMetadataObject], from c: AVCaptureConnection) {
            guard let s = (objs.first as? AVMetadataMachineReadableCodeObject)?.stringValue else { return }
            // Giữ máy trước cùng một mã thì chỉ báo một lần; đưa ra xa rồi quét lại vẫn được.
            defer { seen = .now }
            guard s != last || Date.now.timeIntervalSince(seen) > 2 else { return }
            last = s
            onCode(s)
        }
    }
}
