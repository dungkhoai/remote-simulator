import AVFoundation
import SwiftUI

/// Luồng hình và điều khiển của một simulator.
@MainActor
final class SimSession: ObservableObject {
    enum Status: Equatable { case connecting, live, retrying }

    let host: Host
    let udid: String
    let layer = AVSampleBufferDisplayLayer()

    @Published var status = Status.connecting
    @Published var pixelSize = CGSize(width: 1206, height: 2622)
    @Published var orientation = "portrait"
    @Published var fps = 0
    @Published private var density: CGFloat? // server chỉ gửi cho Android
    @Published var inputBlocked: String?

    private var video: URLSessionWebSocketTask?
    private var control: URLSessionWebSocketTask?
    private var loops: [Task<Void, Never>] = []
    private var format: CMVideoFormatDescription?
    private var frames = 0
    private var lastSize = 0
    private var ack = 0

    init(host: Host, udid: String) {
        self.host = host
        self.udid = udid
        layer.videoGravity = .resize
    }

    func open() {
        guard loops.isEmpty else { return }
        loops = [
            Task { await self.runVideo() },
            Task { await self.runControl() },
            Task {
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(1))
                    self.fps = self.frames
                    self.frames = 0
                }
            },
        ]
    }
    func close() {
        loops.forEach { $0.cancel() }
        loops = []
        video?.cancel(with: .goingAway, reason: nil)
        control?.cancel(with: .goingAway, reason: nil)
        video = nil
        control = nil
    }

    // MARK: Hình

    private func runVideo() async {
        while !Task.isCancelled {
            do {
                try await host.start(udid) // cũng dựng lại phiên nếu host vừa khởi động lại
                let ws = host.socket("/helper/\(udid)/stream.avcc")
                video = ws
                ws.resume()
                // Màn hình tĩnh vẫn có gói đều đặn; im lặng 8 giây là đã mất kết nối.
                var last = ContinuousClock.now
                let watchdog = Task { @MainActor in
                    while !Task.isCancelled {
                        try? await Task.sleep(for: .seconds(2))
                        if ContinuousClock.now - last > .seconds(8) { ws.cancel(); return }
                    }
                }
                defer { watchdog.cancel(); ws.cancel() }
                while !Task.isCancelled {
                    guard case .data(let d) = try await ws.receive() else { continue }
                    last = .now
                    try consume(d)
                }
            } catch {}
            if Task.isCancelled { return }
            status = .retrying
            try? await Task.sleep(for: .seconds(1))
        }
    }

    /// Mỗi gói: [độ dài u32 BE][tag][dữ liệu], độ dài gồm cả tag.
    private func consume(_ data: Data) throws {
        var i = data.startIndex
        while data.endIndex - i >= 5 {
            let n = data[i..<i + 4].reduce(0) { $0 << 8 | Int($1) }
            guard n >= 1, data.endIndex - i - 4 >= n else { return }
            let payload = data.subdata(in: (i + 5)..<(i + 4 + n))
            switch data[i + 4] {
            case 1: format = try Self.makeFormat(payload)
            case 2: try show(payload, key: true)
            case 3: try show(payload, key: false)
            default: break
            }
            i += 4 + n
        }
    }

    static func makeFormat(_ avcC: Data) throws -> CMVideoFormatDescription {
        let b = [UInt8](avcC)
        var sets: [[UInt8]] = [], p = 5
        func readSets(_ count: Int) throws {
            for _ in 0..<count {
                guard p + 2 <= b.count else { throw APIError(message: "avcC hỏng") }
                let n = Int(b[p]) << 8 | Int(b[p + 1])
                p += 2
                guard p + n <= b.count else { throw APIError(message: "avcC hỏng") }
                sets.append(Array(b[p..<p + n]))
                p += n
            }
        }
        guard b.count > 6 else { throw APIError(message: "avcC hỏng") }
        p = 6
        try readSets(Int(b[5] & 0x1f))
        guard p < b.count else { throw APIError(message: "avcC hỏng") }
        p += 1
        try readSets(Int(b[p - 1]))
        let joined = sets.flatMap { $0 }
        var out: CMFormatDescription?
        let st = joined.withUnsafeBufferPointer { buf -> OSStatus in
            var off = 0
            let ptrs = sets.map { s -> UnsafePointer<UInt8> in defer { off += s.count }; return buf.baseAddress! + off }
            return CMVideoFormatDescriptionCreateFromH264ParameterSets(
                allocator: nil, parameterSetCount: sets.count, parameterSetPointers: ptrs, parameterSetSizes: sets.map(\.count),
                nalUnitHeaderLength: Int32(b[4] & 3) + 1, formatDescriptionOut: &out)
        }
        guard st == noErr, let out else { throw APIError(message: "Không đọc được định dạng hình (\(st))") }
        return out
    }

    private func show(_ data: Data, key: Bool) throws {
        guard let format, !data.isEmpty else { return }
        let r = layer.sampleBufferRenderer
        if r.status == .failed || r.requiresFlushToResumeDecoding {
            r.flush()
            if !key { throw APIError(message: "Cần khung hình khoá") } // nối lại để nhận khung khoá mới
        }
        var block: CMBlockBuffer?
        CMBlockBufferCreateWithMemoryBlock(allocator: nil, memoryBlock: nil, blockLength: data.count, blockAllocator: nil,
                                           customBlockSource: nil, offsetToData: 0, dataLength: data.count, flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block)
        guard let block else { return }
        _ = data.withUnsafeBytes { CMBlockBufferReplaceDataBytes(with: $0.baseAddress!, blockBuffer: block, offsetIntoDestination: 0, dataLength: data.count) }
        var sample: CMSampleBuffer?, size = data.count
        var timing = CMSampleTimingInfo(duration: .invalid, presentationTimeStamp: CMClockGetTime(CMClockGetHostTimeClock()), decodeTimeStamp: .invalid)
        CMSampleBufferCreateReady(allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: 1, sampleTimingEntryCount: 1,
                                  sampleTimingArray: &timing, sampleSizeEntryCount: 1, sampleSizeArray: &size, sampleBufferOut: &sample)
        guard let sample, let a = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: true) as? [NSMutableDictionary] else { return }
        a.first?[kCMSampleAttachmentKey_DisplayImmediately] = true
        a.first?[kCMSampleAttachmentKey_NotSync] = !key
        r.enqueue(sample)
        // Màn hình đứng yên thì host vẫn gửi lại khung cũ, có cỡ gần như y hệt khung trước. Chỉ đếm khung có thay đổi.
        if data.count > 1000, abs(data.count - lastSize) > 32 { frames += 1 }
        lastSize = data.count
        if status != .live { status = .live }
    }

    // MARK: Điều khiển

    private struct Config: Decodable { let width: Double, height: Double, orientation: String, scale: Double? }
    private struct Ack: Decodable { let ok: Bool, error: String? }

    private func runControl() async {
        while !Task.isCancelled {
            do {
                let ws = host.socket("/helper/\(udid)/ws")
                control = ws
                ws.resume()
                // Lần nhập đầu tiên bắt host kiểm tra trạng thái cảm ứng, khá lâu, khiến cú vuốt đầu bị dồn thành một chạm.
                // Nhả phím Cmd (vô hại) để việc kiểm tra xong trước khi người dùng chạm.
                send(6, ["type": "up", "usage": 0xe3], confirm: true)
                while !Task.isCancelled {
                    guard case .data(let d) = try await ws.receive(), let tag = d.first else { continue }
                    let body = d.dropFirst()
                    if tag == 0x82, let c = try? JSONDecoder().decode(Config.self, from: body), c.width > 0, c.height > 0 {
                        pixelSize = CGSize(width: c.width, height: c.height)
                        orientation = c.orientation
                        density = c.scale.map { CGFloat($0) }
                    } else if tag == 0x84, let a = try? JSONDecoder().decode(Ack.self, from: body) {
                        if a.ok { inputBlocked = nil } else if let e = a.error { inputBlocked = e }
                    }
                }
            } catch {}
            try? await Task.sleep(for: .seconds(1))
        }
    }

    private func send(_ tag: UInt8, _ body: [String: Any], confirm: Bool = false) {
        var b = body
        if confirm { ack += 1; b["ack"] = ack }
        guard let ws = control, let j = try? JSONSerialization.data(withJSONObject: b) else { return }
        ws.send(.data(Data([tag]) + j)) { _ in }
    }

    func touch(_ type: String, _ p: CGPoint, edge: Int) {
        var b: [String: Any] = ["type": type, "x": p.x, "y": p.y]
        if edge != 0 { b["edge"] = edge }
        send(3, b, confirm: type == "begin")
    }
    func twoFingers(_ type: String, _ a: CGPoint, _ b: CGPoint) {
        send(5, ["type": type, "x1": a.x, "y1": a.y, "x2": b.x, "y2": b.y])
    }
    func button(_ name: String) { send(4, ["button": name], confirm: true) }
    func rotate() {
        let next = ["portrait": "landscape_right", "landscape_right": "portrait_upside_down", "portrait_upside_down": "landscape_left", "landscape_left": "portrait"]
        var to = next[orientation] ?? "portrait"
        if !isPad, to == "portrait_upside_down" { to = "landscape_left" } // iPhone không có tư thế lộn ngược
        send(7, ["orientation": to])
    }
    func key(_ usage: Int) {
        send(6, ["type": "down", "usage": usage])
        send(6, ["type": "up", "usage": usage])
    }
    func paste(_ text: String) async throws {
        try await host.type(udid, text)
    }

    // MARK: Hình học

    /// Khung hình thô luôn theo chiều dọc của máy; khi simulator nằm ngang thì xoay lúc hiển thị.
    var rotation: Double {
        let rawLandscape = pixelSize.width > pixelSize.height
        switch orientation {
        case "landscape_left": return rawLandscape ? 0 : 90
        case "landscape_right": return rawLandscape ? 0 : -90
        case "portrait_upside_down": return 180
        default: return 0
        }
    }
    var displaySize: CGSize {
        abs(rotation) == 90 ? CGSize(width: pixelSize.height, height: pixelSize.width) : pixelSize
    }
    var unitName: String { density == nil ? "pt" : "dp" }
    /// Số pixel trên một point (iOS) hoặc dp (Android) của máy ảo.
    var scale: CGFloat { density ?? (min(pixelSize.width, pixelSize.height) > 1000 && !isPad ? 3 : 2) }
    private var isPad: Bool { max(pixelSize.width, pixelSize.height) / min(pixelSize.width, pixelSize.height) < 1.6 }
}
