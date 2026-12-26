import CryptoKit
import Foundation
import Security

/// Nội dung mã QR do server in ra.
struct Pairing: Codable, Equatable {
    var n: String   // tên máy Mac
    var t: String   // token
    var f: String   // SHA-256 của chứng chỉ dùng trong mạng LAN
    var l: [String] // địa chỉ LAN
    var p: String?  // địa chỉ từ xa
    var m: String?  // server hộp thư, nơi máy Mac để lại địa chỉ mới

    init?(link: String) {
        // Mã QR chứa địa chỉ trang mở app, trang đó gọi app bằng remotesim://. Nhận cả hai.
        guard let c = URLComponents(string: link.trimmingCharacters(in: .whitespacesAndNewlines)) else { return nil }
        var b64: String?
        if c.scheme == "remotesim" { b64 = c.queryItems?.first { $0.name == "d" }?.value }
        if c.scheme == "https", c.host == "dungkhoai.github.io", c.path == "/remote-simulator/pair/", let f = c.fragment, f.hasPrefix("d=") { b64 = String(f.dropFirst(2)) }
        guard let b64 else { return nil }
        guard let data = Data(base64URL: b64), let v = try? JSONDecoder().decode(Pairing.self, from: data),
              (v.l + [v.p].compactMap { $0 }).allSatisfy({ $0.hasPrefix("https://") }) else { return nil }
        self = v
    }

    // MARK: Lưu trong Keychain, mỗi máy Mac phân biệt bằng chứng chỉ của nó

    private static func query(_ account: String) -> [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: "pairing", kSecAttrAccount: account]
    }
    private static func read(_ account: String) -> Data? {
        var out: CFTypeRef?
        let q = query(account).merging([kSecReturnData: true]) { $1 }
        return SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess ? out as? Data : nil
    }
    private static func write(_ all: [Pairing]) {
        guard let d = try? JSONEncoder().encode(all) else { return }
        SecItemDelete(query("hosts") as CFDictionary)
        let q = query("hosts").merging([kSecValueData: d, kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]) { $1 }
        SecItemAdd(q as CFDictionary, nil)
    }
    static func all() -> [Pairing] {
        if let d = read("hosts") { return (try? JSONDecoder().decode([Pairing].self, from: d)) ?? [] }
        // Bản app cũ chỉ lưu một máy.
        guard let d = read("host"), let old = try? JSONDecoder().decode(Pairing.self, from: d) else { return [] }
        write([old])
        SecItemDelete(query("host") as CFDictionary)
        return [old]
    }
    func save() {
        var list = Self.all()
        if let i = list.firstIndex(where: { $0.f == f }) { list[i] = self } else { list.append(self) }
        Self.write(list)
    }
    func remove() { Self.write(Self.all().filter { $0.f != f }) }
    /// Bản đã lưu mới nhất của cùng máy Mac này.
    var latest: Pairing { Self.all().first { $0.f == f } ?? self }

    // MARK: Hộp thư địa chỉ

    /// Địa chỉ từ xa mới nhất do máy Mac để lại. Chỉ nhận thư có chữ ký đúng, vì sau đó app sẽ gửi token tới địa chỉ này.
    func mailboxURL() async -> String? {
        guard let m, m.hasPrefix("https://") else { return nil }
        let key = SymmetricKey(data: Data(t.utf8))
        let topic = HMAC<SHA256>.authenticationCode(for: Data("topic".utf8), using: key).map { String(format: "%02x", $0) }.joined().prefix(40)
        guard let url = URL(string: "\(m)/rs-\(topic)/json?poll=1&since=12h"),
              let (data, _) = try? await URLSession.shared.data(for: URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 8)) else { return nil }
        struct Line: Decodable { let message: String? }
        struct Letter: Decodable { let u: String, t: Int }
        let letters = data.split(separator: 10).compactMap { line -> Letter? in
            guard let parts = (try? JSONDecoder().decode(Line.self, from: line))?.message?.split(separator: "."), parts.count == 2,
                  let mac = Data(hex: String(parts[1])),
                  HMAC<SHA256>.isValidAuthenticationCode(mac, authenticating: Data("address.\(parts[0])".utf8), using: key),
                  let body = Data(base64URL: String(parts[0])) else { return nil }
            return try? JSONDecoder().decode(Letter.self, from: body)
        }
        return letters.max { $0.t < $1.t }.map(\.u).flatMap { $0.hasPrefix("https://") ? $0 : nil }
    }
}

extension Data {
    init?(base64URL s: String) {
        var b = s.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        while b.count % 4 != 0 { b += "=" }
        self.init(base64Encoded: b)
    }
    init?(hex: String) {
        let c = Array(hex.utf8)
        guard c.count % 2 == 0 else { return nil }
        self.init()
        for i in stride(from: 0, to: c.count, by: 2) {
            guard let b = UInt8(String(decoding: c[i...i + 1], as: UTF8.self), radix: 16) else { return nil }
            append(b)
        }
    }
}

struct APIError: LocalizedError {
    let message: String
    /// Thông báo của server là tiếng Việt cố định nên dùng luôn làm khoá dịch; câu chưa có bản dịch thì giữ nguyên.
    var errorDescription: String? { Bundle.main.localizedString(forKey: message, value: message, table: nil) }
}

struct Simulator: Decodable, Identifiable, Hashable {
    let device: String, name: String, runtime: String, state: String
    let platform: String? // server cũ không gửi
    var id: String { device }
    var booted: Bool { state == "Booted" }
    var isPad: Bool { name.contains("iPad") }
    var isAndroid: Bool { platform == "android" }
    var os: String {
        let p = (runtime.components(separatedBy: "SimRuntime.").last ?? runtime).split(separator: "-")
        return p.count >= 3 ? "\(p[0]) \(p[1]).\(p[2])" : runtime
    }
}
struct SimApp: Decodable, Identifiable { let bundleId: String, name: String; var id: String { bundleId } }
struct Stats: Decodable { let bundleId: String?, cpu: Double, memoryMB: Int }
struct BugResult: Decodable { let id: String, path: String, markdown: String, log: String, regions: Int? }

/// Kết nối đã xác thực tới host. Trong LAN dùng chứng chỉ ghim theo mã QR, từ xa dùng chứng chỉ công khai.
final class Host: NSObject, URLSessionDelegate, @unchecked Sendable {
    let pairing: Pairing
    private(set) var base: URL!
    private(set) var isLAN = false
    private let lanHosts: Set<String>
    private(set) lazy var session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 60
        c.waitsForConnectivity = false
        c.httpAdditionalHeaders = ["Authorization": "Bearer \(pairing.t)"]
        return URLSession(configuration: c, delegate: self, delegateQueue: nil)
    }()

    private init(_ p: Pairing) {
        pairing = p
        lanHosts = Set(p.l.compactMap { URL(string: $0)?.host()?.lowercased() })
    }
    deinit { session.invalidateAndCancel() }

    private struct Info: Decodable { let name: String, publicURL: String?, mailbox: String? }

    /// Thử mọi địa chỉ cùng lúc, lấy địa chỉ trả lời trước. LAN được ưu tiên 0,7 giây.
    static func connect(_ pairing: Pairing) async throws -> Host {
        let host = Host(pairing)
        _ = host.session
        let urls = pairing.l.map { ($0, true) } + [pairing.p].compactMap { $0 }.map { ($0, false) }
        var lastError: Error = APIError(message: "Không có địa chỉ máy Mac")
        let found = await withTaskGroup(of: Result<(URL, Bool, Info), Error>.self) { group -> (URL, Bool, Info)? in
            for (s, lan) in urls {
                guard let u = URL(string: s) else { continue }
                group.addTask {
                    do {
                        if !lan { try await Task.sleep(for: .milliseconds(700)) }
                        let info: Info = try await host.get("/rs/info", base: u, timeout: 8)
                        return .success((u, lan, info))
                    } catch { return .failure(error) }
                }
            }
            if pairing.m != nil {
                group.addTask {
                    do {
                        // Địa chỉ đã lưu có thể cũ, hỏi hộp thư song song.
                        guard let s = await pairing.mailboxURL(), s != pairing.p, let u = URL(string: s) else { throw CancellationError() }
                        let info: Info = try await host.get("/rs/info", base: u, timeout: 10)
                        return .success((u, false, info))
                    } catch { return .failure(error) }
                }
            }
            for await r in group {
                switch r {
                case .success(let v): group.cancelAll(); return v
                case .failure(let e): if !(e is CancellationError) { lastError = e }
                }
            }
            return nil
        }
        guard let found else { throw lastError }
        host.base = found.0
        host.isLAN = found.1
        // Địa chỉ từ xa đổi mỗi lần server khởi động lại, nên cập nhật khi có dịp.
        var p = pairing
        if found.1 || found.2.publicURL != nil { p.p = found.2.publicURL }
        if let m = found.2.mailbox { p.m = m }
        if p != pairing { p.save() }
        return host
    }

    func urlSession(_ s: URLSession, didReceive ch: URLAuthenticationChallenge) async -> (URLSession.AuthChallengeDisposition, URLCredential?) {
        guard ch.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
              lanHosts.contains(ch.protectionSpace.host.lowercased()) else { return (.performDefaultHandling, nil) }
        guard let trust = ch.protectionSpace.serverTrust,
              let leaf = (SecTrustCopyCertificateChain(trust) as? [SecCertificate])?.first else { return (.cancelAuthenticationChallenge, nil) }
        let hex = SHA256.hash(data: SecCertificateCopyData(leaf) as Data).map { String(format: "%02x", $0) }.joined()
        return hex == pairing.f ? (.useCredential, URLCredential(trust: trust)) : (.cancelAuthenticationChallenge, nil)
    }

    // MARK: HTTP

    private func url(_ path: String, base b: URL? = nil) -> URL { URL(string: path, relativeTo: b ?? base)!.absoluteURL }

    func check(_ data: Data, _ r: URLResponse) throws {
        guard let h = r as? HTTPURLResponse, !(200..<300).contains(h.statusCode) else { return }
        // Server cũ có đường dẫn cùng dạng nhưng chỉ nhận GET.
        if h.statusCode == 405 { throw APIError(message: "Máy Mac đang chạy bản cũ nên chưa sửa hay xoá bug được. Cập nhật và chạy lại server rồi thử lại.") }
        let body = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        throw APIError(message: (body?["message"] ?? body?["error"]) as? String ?? String(localized: "Máy Mac trả lỗi \(h.statusCode)"))
    }
    func data(_ path: String, base: URL? = nil, timeout: TimeInterval = 30) async throws -> Data {
        let (d, r) = try await session.data(for: URLRequest(url: url(path, base: base), timeoutInterval: timeout))
        try check(d, r)
        return d
    }
    func get<T: Decodable>(_ path: String, base: URL? = nil, timeout: TimeInterval = 30) async throws -> T {
        try JSONDecoder().decode(T.self, from: await data(path, base: base, timeout: timeout))
    }
    private func postRequest(_ path: String, _ body: [String: Any]) throws -> URLRequest {
        var q = URLRequest(url: url(path), timeoutInterval: 120)
        q.httpMethod = "POST"
        q.setValue("application/json", forHTTPHeaderField: "Content-Type")
        q.httpBody = try JSONSerialization.data(withJSONObject: body)
        return q
    }
    @discardableResult
    func post(_ path: String, _ body: [String: Any] = [:]) async throws -> Data {
        let (d, r) = try await session.data(for: postRequest(path, body))
        try check(d, r)
        return d
    }
    func socket(_ path: String) -> URLSessionWebSocketTask {
        var c = URLComponents(url: url(path), resolvingAgainstBaseURL: false)!
        c.scheme = "wss"
        let t = session.webSocketTask(with: c.url!)
        t.maximumMessageSize = 32 * 1024 * 1024
        return t
    }

    // MARK: Lệnh

    func simulators() async throws -> [Simulator] {
        struct R: Decodable { let devices: [Simulator] }
        return try await (get("/grid/api") as R).devices
    }
    func start(_ id: String) async throws { try await post("/grid/api/start", ["udid": id]) }
    func shutdown(_ id: String) async throws { try await post("/grid/api/shutdown", ["udid": id]) }
    func screenshot(_ id: String) async throws -> Data { try await data("/helper/\(id)/screenshot") }
    func startRecording(_ id: String) async throws { try await post("/helper/\(id)/recording/start") }
    func stopRecording(_ id: String) async throws -> URL {
        let (tmp, r) = try await session.download(for: postRequest("/helper/\(id)/recording/stop", [:]))
        if let h = r as? HTTPURLResponse, h.statusCode != 200 { try check((try? Data(contentsOf: tmp)) ?? Data(), r) }
        let out = FileManager.default.temporaryDirectory.appending(path: "simulator-\(Int(Date().timeIntervalSince1970)).mp4")
        try FileManager.default.moveItem(at: tmp, to: out)
        return out
    }
    func apps(_ id: String) async throws -> [SimApp] {
        struct R: Decodable { let apps: [SimApp] }
        return try await (get("/rs/apps?device=\(id)") as R).apps
    }
    func launch(_ id: String, _ bundle: String) async throws { try await post("/rs/launch?device=\(id)", ["bundleId": bundle]) }
    func openURL(_ id: String, _ link: String) async throws { try await post("/openurl?device=\(id)", ["url": link]) }
    func type(_ id: String, _ text: String) async throws { try await post("/rs/type?device=\(id)", ["text": text]) }
    private struct Keyboard: Decodable { let on: Bool }
    func keyboard(_ id: String) async throws -> Bool { try await (get("/rs/keyboard?device=\(id)") as Keyboard).on }
    func setKeyboard(_ id: String, _ on: Bool) async throws -> Bool {
        try JSONDecoder().decode(Keyboard.self, from: await post("/rs/keyboard?device=\(id)", ["on": on])).on
    }
    func stats(_ id: String) async throws -> Stats { try await get("/rs/stats?device=\(id)", timeout: 8) }
    func repairInput(_ id: String) async throws { try await post("/rs/repair?device=\(id)") }
    func reportBug(_ id: String, title: String, note: String, jpeg: Data?, regions: [[String: Any]] = []) async throws -> BugResult {
        var b: [String: Any] = ["title": title, "note": note, "regions": regions]
        b["screenshot"] = jpeg?.base64EncodedString()
        return try JSONDecoder().decode(BugResult.self, from: await post("/rs/bug?device=\(id)", b))
    }
    func bugs() async throws -> [BugSummary] {
        struct R: Decodable { let bugs: [BugSummary] }
        do { return try await (get("/rs/bugs") as R).bugs } catch let e as APIError where e.message == "Không có đường dẫn này" {
            throw APIError(message: "Máy Mac đang chạy bản cũ nên chưa xem được lịch sử bug. Cập nhật và chạy lại server rồi thử lại.")
        }
    }
    private func bugPath(_ id: String) -> String { "/rs/bugs/\(id.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? id)" }
    func bug(_ id: String) async throws -> BugDetail { try await get(bugPath(id)) }
    func editBug(_ id: String, title: String?, note: String, regions: [String]) async throws -> BugDetail {
        var b: [String: Any] = ["note": note, "regions": regions]
        b["title"] = title
        return try JSONDecoder().decode(BugDetail.self, from: await post(bugPath(id) + "/edit", b))
    }
    func deleteBug(_ id: String) async throws { try await post(bugPath(id) + "/delete") }
    func setBugStatus(_ id: String, _ s: BugStatus) async throws {
        try await post(bugPath(id) + "/status", ["status": s.rawValue])
    }
    func bugImage(_ id: String, _ file: String) async throws -> Data { try await data(bugPath(id) + "/\(file)") }
}
