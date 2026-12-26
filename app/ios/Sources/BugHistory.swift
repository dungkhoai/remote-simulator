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
    var summary: BugSummary {
        BugSummary(status: status, id: id, title: title, time: time, simulator: simulator, app: app, note: note, regions: regions.map(\.note), crash: crash, images: images)
    }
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
    @State private var deleting: BugSummary?
    @State private var failure: String?

    private var shown: [BugSummary] {
        let some = (bugs ?? []).filter { filter == nil || $0.status == filter }
        guard !search.isEmpty else { return some }
        return some.filter { b in ([bugTitle(b.title), b.app ?? "", b.simulator ?? "", b.note] + b.regions).contains { $0.localizedCaseInsensitiveContains(search) } }
    }
    var body: some View {
        List(shown) { b in
            NavigationLink { BugDetailView(host: host, id: b.id) { change(b.id, $0) } } label: { row(b) }
                .swipeActions(edge: .trailing, allowsFullSwipe: false) { deleteButton(b).tint(.red) }
                .contextMenu { deleteButton(b) }
        }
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
            .deleteBugAlert(Binding { deleting != nil } set: { if !$0 { deleting = nil } }) { if let b = deleting { delete(b) } }
            .errorAlert("Không thực hiện được", $failure)
            .refreshable { await load() }
            .task { if bugs == nil { await load() } }
    }
    /// Hỏi lại trước khi xoá, nên không dùng vai trò phá huỷ: hàng sẽ biến mất trước khi kịp trả lời.
    private func deleteButton(_ b: BugSummary) -> some View { Button("Xoá", systemImage: "trash") { deleting = b } }
    /// `nil` là bug đã bị xoá.
    private func change(_ id: String, _ new: BugSummary?) {
        guard let i = bugs?.firstIndex(where: { $0.id == id }) else { return }
        withAnimation { if let new { bugs?[i] = new } else { bugs?.remove(at: i) } }
    }
    private func delete(_ b: BugSummary) {
        Task { do { try await host.deleteBug(b.id); change(b.id, nil) } catch { failure = error.localizedDescription } }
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
    let host: Host, id: String
    /// Báo cho danh sách biết bug đã đổi, hoặc `nil` khi đã xoá.
    let onChange: (BugSummary?) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var bug: BugDetail?
    @State private var failure: String?
    @State private var error: String?
    @State private var shared: Shared?
    @State private var sharing = false
    @State private var editing = false
    @State private var askDelete = false
    @State private var deleting = false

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
                    if sharing || deleting { ProgressView() } else {
                        Menu("Thao tác với bug", systemImage: "ellipsis.circle") {
                            Button("Sửa bug", systemImage: "pencil") { editing = true }
                            Button("Chia sẻ báo cáo", systemImage: "square.and.arrow.up") { share(bug) }
                            Divider()
                            Button("Xoá bug", systemImage: "trash", role: .destructive) { askDelete = true }
                        }
                    }
                }
            }
        }
        .task { if bug == nil { await load() } }
        .sheet(item: $shared) { ShareSheet(items: $0.items) }
        .sheet(isPresented: $editing) {
            if let bug { NavigationStack { BugEditView(host: host, bug: bug) { self.bug = $0; onChange($0.summary) } } }
        }
        .deleteBugAlert($askDelete, delete)
        .errorAlert("Không thực hiện được", $failure)
    }
    @ViewBuilder private func content(_ b: BugDetail) -> some View {
        Section {
            Text(bugTitle(b.title)).font(.title3.weight(.semibold)).textSelection(.enabled)
            if !b.note.isEmpty { Text(b.note).textSelection(.enabled) }
            Button("Sửa bug", systemImage: "pencil") { editing = true }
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
            do { try await host.setBugStatus(id, s); if let bug { onChange(bug.summary) } } catch {
                bug?.status = old
                failure = error.localizedDescription
            }
        }
    }
    private func delete() {
        deleting = true
        Task {
            defer { deleting = false }
            do { try await host.deleteBug(id); dismiss(); onChange(nil) } catch { failure = error.localizedDescription }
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

/// Sửa tiêu đề, ghi chú chung và ghi chú của từng vùng.
private struct BugEditView: View {
    let host: Host, bug: BugDetail, onSaved: (BugDetail) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var title: String
    @State private var note: String
    @State private var regions: [String]
    @State private var saving = false
    @State private var askDiscard = false
    @State private var failure: String?

    init(host: Host, bug: BugDetail, onSaved: @escaping (BugDetail) -> Void) {
        self.host = host; self.bug = bug; self.onSaved = onSaved
        _title = State(initialValue: bugTitle(bug.title))
        _note = State(initialValue: bug.note)
        _regions = State(initialValue: bug.regions.map(\.note))
    }
    private var titleChanged: Bool { title != bugTitle(bug.title) }
    private var changed: Bool { titleChanged || note != bug.note || regions != bug.regions.map(\.note) }

    var body: some View {
        Form {
            Section("Tiêu đề") { TextField("Tiêu đề", text: $title, axis: .vertical).lineLimit(1...3) }
            ForEach(regions.indices, id: \.self) { i in
                Section {
                    if let f = bug.regions[i].image { BugImage(host: host, bug: bug.id, file: f).frame(maxWidth: .infinity, minHeight: 60, maxHeight: 140) }
                    TextField("Lỗi gì ở vùng này?", text: $regions[i], axis: .vertical).lineLimit(2...10)
                } header: { Text("Vùng \(i + 1)") }
            }
            Section("Ghi chú chung") {
                TextField("Các bước gặp lỗi, kết quả mong đợi…", text: $note, axis: .vertical).lineLimit(3...12)
            }
        }
        .disabled(saving)
        .navigationTitle("Sửa bug").navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .cancellationAction) { Button("Huỷ") { if changed { askDiscard = true } else { dismiss() } }.disabled(saving) }
            ToolbarItem(placement: .confirmationAction) {
                if saving { ProgressView() } else {
                    Button("Lưu", action: save).disabled(!changed || title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
        .interactiveDismissDisabled(changed)
        .alert("Bỏ các thay đổi?", isPresented: $askDiscard) {
            Button("Bỏ thay đổi", role: .destructive) { dismiss() }
            Button("Sửa tiếp", role: .cancel) {}
        }
        .errorAlert("Không thực hiện được", $failure)
    }
    private func save() {
        saving = true
        Task {
            defer { saving = false }
            // Không gửi tiêu đề khi chưa đổi, để máy tính tự đổi theo ghi chú đầu nếu tiêu đề lấy từ đó.
            do { onSaved(try await host.editBug(bug.id, title: titleChanged ? title : nil, note: note, regions: regions)); dismiss() }
            catch { failure = error.localizedDescription }
        }
    }
}

private extension View {
    func deleteBugAlert(_ shown: Binding<Bool>, _ delete: @escaping () -> Void) -> some View {
        alert("Xoá bug này?", isPresented: shown) {
            Button("Xoá", role: .destructive, action: delete)
            Button("Huỷ", role: .cancel) {}
        } message: { Text("Báo cáo, ảnh và log của bug sẽ bị xoá khỏi máy tính. Không khôi phục được.") }
    }
}
