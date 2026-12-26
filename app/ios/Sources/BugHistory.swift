import SwiftUI

enum BugStatus: String, Decodable, CaseIterable, Identifiable {
    case open, inProgress = "in_progress", fixed
    var id: Self { self }
    var label: LocalizedStringKey {
        switch self { case .open: "Chưa sửa"; case .inProgress: "Đang sửa"; case .fixed: "Đã sửa" }
    }
    var icon: String {
        switch self { case .open: "circle"; case .inProgress: "circle.lefthalf.filled"; case .fixed: "checkmark.circle.fill" }
    }
    var color: Color {
        switch self { case .open: .red; case .inProgress: .orange; case .fixed: .green }
    }
}
struct BugSummary: Decodable, Identifiable {
    var status: BugStatus
    let id: String, title: String, time: String?, simulator: String?, app: String?, note: String, regions: [String], crash: Bool, images: [String]
}
struct BugDetail: Decodable {
    struct Place: Decodable { let x: Int, y: Int, width: Int, height: Int, unit: String }
    struct Region: Decodable { let note: String, place: Place?, image: String? }
    var status: BugStatus
    let id: String, title: String, time: String?, simulator: String?, app: String?, note: String, regions: [Region], crash: Bool, images: [String]
    let path: String, markdown: String, log: String
}

/// Báo cáo ghi bằng tiếng Việt; các giá trị mặc định cần đổi theo ngôn ngữ của app.
private func bugTitle(_ s: String) -> String { Bundle.main.localizedString(forKey: s, value: s, table: nil) }
private func bugApp(_ s: String?) -> String? { s == "không xác định" ? nil : s }
private func bugTime(_ s: String?, _ date: Date.FormatStyle.DateStyle = .abbreviated) -> String {
    guard let s else { return "" }
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.dateFormat = "HH:mm:ss dd/MM/yyyy"
    return f.date(from: s)?.formatted(date: date, time: .shortened) ?? s
}

/// Ảnh nằm trên máy Mac, tải qua kết nối đã xác thực.
private struct BugImage: View {
    let host: Host, bug: String, file: String
    @State private var image: UIImage?
    @State private var failed = false
    var body: some View {
        Group {
            if let image { Image(uiImage: image).resizable().scaledToFit() }
            else if failed { Image(systemName: "photo").foregroundStyle(.secondary) }
            else { ProgressView() }
        }
        .task {
            guard image == nil else { return }
            do {
                let d = try await host.bugImage(bug, file)
                image = await UIImage(data: d)?.byPreparingForDisplay()
                failed = image == nil
            } catch { failed = !Task.isCancelled }
        }
    }
}

/// Các bug đã ghi trên máy Mac này, mới nhất trước.
struct BugHistoryView: View {
    let host: Host
    @State private var bugs: [BugSummary]?
    @State private var error: String?
    @State private var search = ""
    @State private var filter: BugStatus?

    private var shown: [BugSummary] {
        let some = (bugs ?? []).filter { filter == nil || $0.status == filter }
        guard !search.isEmpty else { return some }
        return some.filter { b in ([bugTitle(b.title), b.app ?? "", b.simulator ?? "", b.note] + b.regions).contains { $0.localizedCaseInsensitiveContains(search) } }
    }
    var body: some View {
        List(shown) { b in NavigationLink { BugDetailView(host: host, id: b.id) { s in
            if let i = bugs?.firstIndex(where: { $0.id == b.id }) { bugs?[i].status = s }
        } } label: { row(b) } }
            .overlay {
                if let error, bugs == nil {
                    ContentUnavailableView {
                        Label("Không tải được lịch sử bug", systemImage: "exclamationmark.triangle")
                    } description: { Text(error) } actions: {
                        Button("Thử lại") { Task { await load() } }.buttonStyle(.borderedProminent)
                    }
                } else if let bugs {
                    if bugs.isEmpty {
                        ContentUnavailableView("Chưa có bug nào", systemImage: "ladybug", description: Text("Bug bạn khoanh hoặc báo sẽ hiện ở đây."))
                    } else if shown.isEmpty { ContentUnavailableView("Không tìm thấy bug nào", systemImage: "magnifyingglass") }
                } else { ProgressView() }
            }
            .searchable(text: $search, prompt: "Tìm bug")
            .navigationTitle("Lịch sử bug").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Picker("Trạng thái", selection: $filter) {
                            Text("Tất cả").tag(BugStatus?.none)
                            ForEach(BugStatus.allCases) { Label($0.label, systemImage: $0.icon).tag(BugStatus?.some($0)) }
                        }
                    } label: { Label("Trạng thái", systemImage: filter == nil ? "line.3.horizontal.decrease.circle" : "line.3.horizontal.decrease.circle.fill") }
                }
            }
            .refreshable { await load() }
            .task { if bugs == nil { await load() } }
    }
    private func row(_ b: BugSummary) -> some View {
        HStack(spacing: 12) {
            Group {
                if let f = b.images.first { BugImage(host: host, bug: b.id, file: f) } else { Image(systemName: "ladybug").foregroundStyle(.secondary) }
            }
            .frame(width: 56, height: 56).background(Color(.tertiarySystemFill)).clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous)).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(bugTitle(b.title)).lineLimit(2)
                Text(verbatim: [bugApp(b.app), b.simulator].compactMap { $0 }.joined(separator: " · ")).font(.footnote).foregroundStyle(.secondary).lineLimit(1)
                HStack(spacing: 8) {
                    HStack(spacing: 3) { Image(systemName: b.status.icon); Text(b.status.label) }.foregroundStyle(b.status.color).layoutPriority(2)
                    if b.crash { Text("Có crash").foregroundStyle(.red).layoutPriority(2) }
                    Text(verbatim: bugTime(b.time, .numeric)).layoutPriority(1)
                }.font(.footnote).foregroundStyle(.secondary).lineLimit(1)
            }
        }
    }
    private func load() async {
        do { bugs = try await host.bugs(); error = nil }
        catch { if !Task.isCancelled { self.error = error.localizedDescription } }
    }
}

struct BugDetailView: View {
    let host: Host, id: String, onStatus: (BugStatus) -> Void
    @State private var bug: BugDetail?
    @State private var failure: String?
    @State private var error: String?
    @State private var shared: Shared?
    @State private var sharing = false

    var body: some View {
        List {
            if let bug { content(bug) }
        }
        .overlay {
            if bug == nil {
                if let error {
                    ContentUnavailableView {
                        Label("Không tải được lịch sử bug", systemImage: "exclamationmark.triangle")
                    } description: { Text(error) } actions: {
                        Button("Thử lại") { Task { await load() } }.buttonStyle(.borderedProminent)
                    }
                } else { ProgressView() }
            }
        }
        .navigationTitle("Báo cáo bug").navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if let bug {
                ToolbarItem(placement: .topBarTrailing) {
                    if sharing { ProgressView() } else { Button("Chia sẻ báo cáo", systemImage: "square.and.arrow.up") { share(bug) }.labelStyle(.iconOnly) }
                }
            }
        }
        .task { if bug == nil { await load() } }
        .sheet(item: $shared) { ShareSheet(items: $0.items) }
        .errorAlert("Không thực hiện được", $failure)
    }
    @ViewBuilder private func content(_ b: BugDetail) -> some View {
        Section {
            Text(bugTitle(b.title)).font(.title3.weight(.semibold)).textSelection(.enabled)
            if !b.note.isEmpty { Text(b.note).textSelection(.enabled) }
            Picker("Trạng thái", selection: Binding { b.status } set: { setStatus($0) }) {
                ForEach(BugStatus.allCases) { Text($0.label).tag($0) }
            }.pickerStyle(.menu).tint(b.status.color)
            LabeledContent("Thời gian") { Text(verbatim: bugTime(b.time)) }
            if let s = b.simulator { LabeledContent("Máy ảo") { Text(verbatim: s) } }
            if let a = bugApp(b.app) { LabeledContent("App") { Text(verbatim: a) } }
            if b.crash { Label("Có crash", systemImage: "exclamationmark.octagon").foregroundStyle(.red) }
        }
        ForEach(Array(b.regions.enumerated()), id: \.offset) { i, r in
            Section {
                if let f = r.image { BugImage(host: host, bug: b.id, file: f).frame(maxWidth: .infinity, minHeight: 60, maxHeight: 220) }
                if r.note.isEmpty { Text("Không có ghi chú").foregroundStyle(.secondary) } else { Text(r.note).textSelection(.enabled) }
            } header: { Text("Vùng \(i + 1)") } footer: {
                if let p = r.place { Text(verbatim: "x \(p.x), y \(p.y), \(p.width) × \(p.height) \(p.unit)") }
            }
        }
        if b.images.contains("screenshot.jpg") {
            Section("Toàn màn hình") { BugImage(host: host, bug: b.id, file: "screenshot.jpg").frame(maxWidth: .infinity, minHeight: 200, maxHeight: 520) }
        }
        Section {
            if !b.log.isEmpty {
                DisclosureGroup { Text(verbatim: b.log).font(.caption2.monospaced()).textSelection(.enabled) } label: { Text("Log") }
            }
        } footer: { Text(verbatim: b.path).textSelection(.enabled) }
    }
    private func load() async {
        do { bug = try await host.bug(id); error = nil }
        catch { if !Task.isCancelled { self.error = error.localizedDescription } }
    }
    /// Đổi ngay trên màn hình, máy Mac không nhận thì trả lại như cũ.
    private func setStatus(_ s: BugStatus) {
        guard let old = bug?.status, old != s else { return }
        bug?.status = s
        Task {
            do { try await host.setBugStatus(id, s); onStatus(s) } catch {
                bug?.status = old
                failure = error.localizedDescription
            }
        }
    }
    private func share(_ b: BugDetail) {
        sharing = true
        Task {
            defer { sharing = false }
            let shot = b.images.contains("screenshot.jpg") ? try? await host.bugImage(b.id, "screenshot.jpg") : nil
            shared = Shared(items: BugResult(id: b.id, path: b.path, markdown: b.markdown, log: b.log, regions: b.regions.count).shareItems(image: shot))
        }
    }
}
