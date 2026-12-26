import SwiftUI

/// Một vùng lỗi. `rect` tính theo tỉ lệ 0…1 của màn hình simulator.
struct BugRegion: Identifiable {
    let id = UUID()
    var rect: CGRect
    var note = ""
}

/// Khoanh bug: đóng băng màn hình, kéo để vẽ vùng lỗi, ghi chú từng vùng, lưu thành một báo cáo.
struct MarkOverlay: View {
    let host: Host, udid: String, image: UIImage
    let points: CGSize // kích thước màn hình simulator tính bằng point
    let onClose: () -> Void

    @State private var regions: [BugRegion] = []
    @State private var drawing: CGRect?
    @State private var editing: BugRegion?
    @State private var saving = false
    @State private var error: String?
    @State private var done: BugResult?
    @State private var annotated: Data?
    @State private var confirmDiscard = false

    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .topLeading) {
                Image(uiImage: image).resizable()
                Color.black.opacity(0.12)
                    .contentShape(Rectangle())
                    .gesture(DragGesture(minimumDistance: 6, coordinateSpace: .named("mark"))
                        .onChanged { drawing = unit($0.startLocation, $0.location, g.size) }
                        .onEnded { v in
                            drawing = nil
                            let r = unit(v.startLocation, v.location, g.size)
                            // Bỏ qua nét quá nhỏ do chạm nhầm.
                            guard r.width * points.width >= 8, r.height * points.height >= 8 else { return }
                            let new = BugRegion(rect: r)
                            regions.append(new)
                            editing = new
                        })
                ForEach(Array(regions.enumerated()), id: \.element.id) { i, r in
                    box(r.rect, g.size, number: i + 1).onTapGesture { editing = r }
                        .accessibilityLabel("Vùng \(i + 1): \(r.note)")
                }
                if let drawing { box(drawing, g.size, number: nil).allowsHitTesting(false) }
                if drawing == nil {
                    // Ảnh nằm ngang còn chỗ trống bên dưới thì đặt thanh ra ngoài, khỏi che ảnh.
                    let below = UIScreen.main.bounds.height - g.frame(in: .global).maxY > 110
                    bar.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom).padding(.bottom, below ? 0 : 28).offset(y: below ? 76 : 0)
                }
            }
        }
        .coordinateSpace(name: "mark")
        .sheet(item: $editing) { r in
            NoteSheet(number: (regions.firstIndex { $0.id == r.id } ?? 0) + 1, note: r.note, image: crop(r.rect),
                      size: "\(Int((r.rect.width * points.width).rounded())) × \(Int((r.rect.height * points.height).rounded())) pt") { text in
                if let i = regions.firstIndex(where: { $0.id == r.id }) { regions[i].note = text }
            } onDelete: {
                regions.removeAll { $0.id == r.id }
            }
            .presentationDetents([.height(224)]).presentationBackground(Color(.systemBackground))
        }
        .sheet(item: $done, onDismiss: onClose) { SavedSheet(result: $0, image: annotated).presentationDetents([.medium, .large]).presentationBackground(Color(.systemBackground)) }
        .confirmationDialog("Bỏ các vùng đã khoanh?", isPresented: $confirmDiscard, titleVisibility: .visible) {
            Button("Bỏ", role: .destructive, action: onClose)
        }
        .alert("Chưa lưu được báo cáo", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })) {} message: { Text(error ?? "") }
    }

    private var bar: some View {
        HStack(spacing: 10) {
            Button { if regions.isEmpty { onClose() } else { confirmDiscard = true } } label: {
                Image(systemName: "xmark").font(.body.weight(.semibold)).frame(width: 44, height: 44).contentShape(Circle())
            }.buttonStyle(.plain).disabled(saving).accessibilityLabel("Huỷ")
            VStack(alignment: .leading, spacing: 0) {
                Text(regions.isEmpty ? "Kéo để khoanh vùng lỗi" : "\(regions.count) vùng").font(.subheadline.weight(.semibold))
                if !regions.isEmpty { Text("Chạm vùng để sửa").font(.caption).foregroundStyle(.secondary) }
            }.padding(.trailing, regions.isEmpty ? 16 : 6)
            if !regions.isEmpty {
                Button(action: save) {
                    Group { if saving { ProgressView().tint(.white) } else { Text("Lưu").font(.body.weight(.semibold)) } }
                        .foregroundStyle(.white).frame(minWidth: 64, minHeight: 44).background(Color.accentColor, in: Capsule())
                }.buttonStyle(.plain).disabled(saving)
            }
        }
        .padding(5).background(.thickMaterial, in: Capsule()).shadow(color: .black.opacity(0.2), radius: 10, y: 3)
    }

    private func box(_ r: CGRect, _ s: CGSize, number: Int?) -> some View {
        let f = CGRect(x: r.minX * s.width, y: r.minY * s.height, width: r.width * s.width, height: r.height * s.height)
        let shape = RoundedRectangle(cornerRadius: 4)
        return shape.fill(.red.opacity(0.1)).overlay(shape.stroke(.white.opacity(0.8), lineWidth: 4)).overlay(shape.stroke(.red, lineWidth: 2))
            .overlay(alignment: .topLeading) {
                if let number {
                    Text("\(number)").font(.caption.bold()).foregroundStyle(.white).frame(width: 22, height: 22).background(.red, in: Circle()).offset(x: -8, y: -8)
                }
            }
            .contentShape(Rectangle())
            .frame(width: f.width, height: f.height).offset(x: f.minX, y: f.minY)
    }
    private func unit(_ a: CGPoint, _ b: CGPoint, _ s: CGSize) -> CGRect {
        func c(_ v: CGFloat, _ m: CGFloat) -> CGFloat { min(max(v / max(m, 1), 0), 1) }
        let x = [c(a.x, s.width), c(b.x, s.width)].sorted(), y = [c(a.y, s.height), c(b.y, s.height)].sorted()
        return CGRect(x: x[0], y: y[0], width: x[1] - x[0], height: y[1] - y[0])
    }

    // MARK: Lưu

    private func pixels(_ r: CGRect) -> CGRect {
        CGRect(x: r.minX * image.size.width, y: r.minY * image.size.height, width: r.width * image.size.width, height: r.height * image.size.height)
    }
    private func render(_ size: CGSize, _ draw: @escaping (CGContext) -> Void) -> Data? {
        let f = UIGraphicsImageRendererFormat()
        f.scale = image.scale
        f.opaque = true
        return UIGraphicsImageRenderer(size: size, format: f).image { draw($0.cgContext) }.jpegData(compressionQuality: 0.85)
    }
    private func crop(_ r: CGRect) -> UIImage? {
        let p = pixels(r)
        return render(p.size) { _ in image.draw(at: CGPoint(x: -p.minX, y: -p.minY)) }.flatMap(UIImage.init(data:))
    }
    private func fullImage() -> Data? {
        let k = image.size.width / points.width // 1 point của simulator
        return render(image.size) { c in
            image.draw(at: .zero)
            for (i, r) in regions.enumerated() {
                let p = pixels(r.rect)
                c.setStrokeColor(UIColor.systemRed.cgColor)
                c.setLineWidth(2 * k)
                c.stroke(p)
                // Giữ số thứ tự nằm trọn trong ảnh.
                let d = 22 * k
                let dot = CGRect(x: min(max(p.minX - d / 3, 0), image.size.width - d), y: min(max(p.minY - d / 3, 0), image.size.height - d), width: d, height: d)
                c.setFillColor(UIColor.systemRed.cgColor)
                c.fillEllipse(in: dot)
                let t = "\(i + 1)" as NSString
                let a: [NSAttributedString.Key: Any] = [.font: UIFont.boldSystemFont(ofSize: 13 * k), .foregroundColor: UIColor.white]
                let s = t.size(withAttributes: a)
                t.draw(at: CGPoint(x: dot.midX - s.width / 2, y: dot.midY - s.height / 2), withAttributes: a)
            }
        }
    }
    private func save() {
        saving = true
        annotated = fullImage()
        let payload: [[String: Any]] = regions.map { r in
            let p = pixels(r.rect)
            var d: [String: Any] = [
                "note": r.note,
                "x": Double(r.rect.minX * points.width), "y": Double(r.rect.minY * points.height),
                "width": Double(r.rect.width * points.width), "height": Double(r.rect.height * points.height),
            ]
            d["image"] = render(p.size) { _ in image.draw(at: CGPoint(x: -p.minX, y: -p.minY)) }?.base64EncodedString()
            return d
        }
        let first = regions.lazy.map(\.note).first { !$0.isEmpty }?.split(separator: "\n").first.map(String.init)
        Task {
            defer { saving = false }
            do {
                let r = try await host.reportBug(udid, title: first ?? "Bug khoanh vùng", note: "", jpeg: annotated, regions: payload)
                // Host bản cũ bỏ qua các vùng mà không báo lỗi; giữ nguyên màn hình để không mất ghi chú.
                guard r.regions == payload.count else {
                    throw APIError(message: "Máy Mac đang chạy bản cũ nên không lưu được ghi chú. Chạy lại ./start.sh rồi bấm Lưu lần nữa, các vùng vẫn còn đây.")
                }
                done = r
            }
            catch { self.error = error.localizedDescription }
        }
    }
}

private struct NoteSheet: View {
    let number: Int
    @State var note: String
    let image: UIImage?
    let size: String
    let onSave: (String) -> Void
    let onDelete: () -> Void
    @Environment(\.dismiss) private var dismiss
    @FocusState private var focus: Bool
    private let common = ["Lệch vị trí", "Sai màu", "Sai chữ", "Bị che", "Bấm không ăn", "Thiếu nội dung"]

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 10) {
                Text("\(number)").font(.subheadline.bold()).foregroundStyle(.white).frame(width: 28, height: 28).background(.red, in: Circle())
                VStack(alignment: .leading, spacing: 0) {
                    Text("Vùng \(number)").font(.headline)
                    Text(size).font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                Button { onDelete(); dismiss() } label: {
                    Image(systemName: "trash").foregroundStyle(.red).frame(width: 44, height: 44).background(Color(.secondarySystemBackground), in: Circle())
                }.accessibilityLabel("Xoá vùng")
                Button { dismiss() } label: {
                    Text("Xong").font(.body.weight(.semibold)).foregroundStyle(.white).padding(.horizontal, 18).frame(minHeight: 44).background(Color.accentColor, in: Capsule())
                }
            }.buttonStyle(.plain)
            HStack(alignment: .top, spacing: 10) {
                if let image {
                    Image(uiImage: image).resizable().scaledToFit().frame(width: 76, height: 76)
                        .background(Color(.secondarySystemBackground)).clipShape(RoundedRectangle(cornerRadius: 12)).accessibilityHidden(true)
                }
                TextField("Lỗi gì ở vùng này?", text: $note, axis: .vertical).lineLimit(1...3).focused($focus)
                    .padding(12).frame(maxWidth: .infinity, minHeight: 76, alignment: .topLeading)
                    .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 12))
                    .onTapGesture { focus = true }
            }
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    ForEach(common, id: \.self) { c in
                        Button { note += note.isEmpty ? c : ", " + c.lowercased() } label: {
                            Text(c).font(.subheadline).padding(.horizontal, 14).frame(minHeight: 36).background(Color(.secondarySystemBackground), in: Capsule())
                        }.buttonStyle(.plain)
                    }
                }.padding(.horizontal)
            }.scrollIndicators(.hidden).padding(.horizontal, -16)
        }
        .padding(.horizontal).padding(.top, 18).frame(maxHeight: .infinity, alignment: .top)
        .onAppear { focus = true }
        .onChange(of: note) { onSave(note) } // vuốt đóng bảng cũng không mất ghi chú
    }
}

private struct SavedSheet: View {
    let result: BugResult, image: Data?
    @Environment(\.dismiss) private var dismiss
    @State private var shared: Shared?

    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                Label { Text("Đã lưu \(result.regions ?? 0) vùng trên máy Mac").font(.headline) } icon: { Image(systemName: "checkmark.circle.fill").foregroundStyle(.green) }
                if let image, let i = UIImage(data: image) {
                    Image(uiImage: i).resizable().scaledToFit().frame(maxHeight: 170).clipShape(RoundedRectangle(cornerRadius: 12))
                }
                Text(result.id).font(.footnote.monospaced()).foregroundStyle(.secondary).multilineTextAlignment(.center).textSelection(.enabled)
                HStack(spacing: 10) {
                    Button { shared = Shared(items: result.shareItems(image: image)) } label: {
                        Label("Chia sẻ", systemImage: "square.and.arrow.up").frame(maxWidth: .infinity, minHeight: 48).background(Color(.secondarySystemBackground), in: Capsule())
                    }
                    Button { dismiss() } label: {
                        Text("Xong").foregroundStyle(.white).frame(maxWidth: .infinity, minHeight: 48).background(Color.accentColor, in: Capsule())
                    }
                }.font(.body.weight(.semibold)).buttonStyle(.plain)
            }.padding(.horizontal).padding(.top, 26)
        }
        .sheet(item: $shared) { ShareSheet(items: $0.items) }
    }
}

extension BugResult: Identifiable {
    func shareItems(image: Data?) -> [Any] {
        let dir = FileManager.default.temporaryDirectory
        let file = dir.appending(path: "\(id).log")
        try? log.write(to: file, atomically: true, encoding: .utf8)
        var items: [Any] = [markdown, file]
        if let image {
            let u = dir.appending(path: "\(id).jpg")
            try? image.write(to: u)
            items.append(u)
        }
        return items
    }
}
