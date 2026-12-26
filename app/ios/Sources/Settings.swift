import SwiftUI

enum Appearance: String, CaseIterable {
    case system, light, dark
    static let key = "appearance"
    var title: LocalizedStringKey { switch self { case .system: "Theo hệ thống"; case .light: "Sáng"; case .dark: "Tối" } }
    /// Đặt ở cửa sổ để mọi bảng đang mở cũng đổi theo.
    @MainActor func apply() {
        let style: UIUserInterfaceStyle = switch self { case .system: .unspecified; case .light: .light; case .dark: .dark }
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes { scene.windows.forEach { $0.overrideUserInterfaceStyle = style } }
    }
}

let repository = "https://github.com/dungkhoai/remote-simulator"

struct SettingsView: View {
    @AppStorage(Appearance.key) private var appearance = Appearance.system
    @Environment(\.openURL) private var openURL
    private var version: String {
        let i = Bundle.main.infoDictionary
        return "\(i?["CFBundleShortVersionString"] as? String ?? "") (\(i?["CFBundleVersion"] as? String ?? ""))"
    }
    private var language: String {
        let code = Bundle.main.preferredLocalizations.first ?? "en"
        return Locale(identifier: code).localizedString(forLanguageCode: code)?.localizedCapitalized ?? code
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    Picker(selection: $appearance) {
                        ForEach(Appearance.allCases, id: \.self) { Text($0.title) }
                    } label: { RowLabel("Giao diện", "circle.lefthalf.filled") }
                    // iOS chỉ cho đổi ngôn ngữ của app trong Cài đặt.
                    Button { openURL(URL(string: UIApplication.openSettingsURLString)!) } label: {
                        LabeledContent { Text(verbatim: language) } label: { RowLabel("Ngôn ngữ", "character.bubble") }
                    }
                }
                Section("Trợ giúp") {
                    GuideLink { RowLabel("Cách dùng", "questionmark.circle") }
                    link("Góp ý hoặc báo lỗi app", "exclamationmark.bubble", "/issues")
                }
                Section("Thông tin app") {
                    LabeledContent { Text(verbatim: version) } label: { RowLabel("Phiên bản", "info.circle") }
                    link("Có gì mới", "sparkles", "/releases")
                    link("Mã nguồn trên GitHub", "chevron.left.forwardslash.chevron.right", "")
                    Link(destination: URL(string: repository + "/blob/main/LICENSE")!) {
                        LabeledContent { Text(verbatim: "MIT") } label: { RowLabel("Giấy phép", "doc.text") }
                    }
                }
            }
            .navigationTitle("Cài đặt").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { CloseButton() } }
        }
        .onChange(of: appearance) { appearance.apply() }
    }
    private func link(_ title: LocalizedStringKey, _ icon: String, _ path: String) -> some View {
        Link(destination: URL(string: repository + path)!) { RowLabel(title, icon) }
    }
}
