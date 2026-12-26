import SwiftUI

extension View {
    /// Nền cho các nút và nhãn nổi trên hình máy ảo: Liquid Glass từ iOS 26, vật liệu mờ ở bản cũ hơn.
    @ViewBuilder func floatingSurface<S: Shape>(_ shape: S, interactive: Bool = false) -> some View {
        if #available(iOS 26, *) {
            glassEffect(interactive ? .regular.interactive() : .regular, in: shape)
        } else {
            background(.regularMaterial, in: shape).shadow(color: .black.opacity(0.15), radius: 8, y: 2)
        }
    }

    func errorAlert(_ title: LocalizedStringKey, _ message: Binding<String?>) -> some View {
        alert(title, isPresented: Binding { message.wrappedValue != nil } set: { if !$0 { message.wrappedValue = nil } }) {} message: { Text(message.wrappedValue ?? "") }
    }
}

/// Nút đóng ở góc bảng.
struct CloseButton: View {
    @Environment(\.dismiss) private var dismiss
    var body: some View { Button("Đóng", systemImage: "xmark") { dismiss() }.labelStyle(.iconOnly) }
}

/// Hàng trong danh sách: biểu tượng màu nhấn, chữ màu thường.
struct RowLabel: View {
    let title: LocalizedStringKey, icon: String
    init(_ title: LocalizedStringKey, _ icon: String) { self.title = title; self.icon = icon }
    var body: some View {
        Label { Text(title).foregroundStyle(Color.primary) } icon: { Image(systemName: icon).foregroundStyle(.tint) }
    }
}

/// Hướng dẫn trên GitHub, theo ngôn ngữ đang hiện trong app.
struct GuideLink<L: View>: View {
    @ViewBuilder let label: L
    private var url: URL {
        let vi = Bundle.main.preferredLocalizations.first?.hasPrefix("vi") == true
        return URL(string: repository + (vi ? "/blob/main/README.vi.md" : "#readme"))!
    }
    var body: some View { Link(destination: url) { label } }
}

struct Shared: Identifiable { let id = UUID(); let items: [Any] }
struct ShareSheet: UIViewControllerRepresentable {
    let items: [Any]
    func makeUIViewController(context: Context) -> UIActivityViewController { UIActivityViewController(activityItems: items, applicationActivities: nil) }
    func updateUIViewController(_ v: UIActivityViewController, context: Context) {}
}
