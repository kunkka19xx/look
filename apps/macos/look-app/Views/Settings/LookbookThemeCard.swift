import SwiftUI

/// A lookbook theme. Installed on the first press, unlike a source: a theme
/// runs nothing, so there are no commands to read first.
struct LookbookThemeCard: View {
    @EnvironmentObject private var themeStore: ThemeStore

    let theme: LookbookCatalog.Theme
    let installed: ThemeInfo?

    @State private var working = false
    @State private var confirmsOverwrite = false
    @State private var failure: String?

    /// Nil when the version installed is the one lookbook has.
    private var overwriteLabel: String? {
        guard let installed, installed.hash != theme.hash else { return nil }
        return installed.hash == nil ? "Replace" : "Update"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                LookbookEntryName(entry: theme)
                Text(theme.id)
                    .font(.system(size: CGFloat(themeStore.settings.fontSize - 3), design: .monospaced))
                    .foregroundStyle(themeStore.mutedTextColor())
                Spacer(minLength: 8)
                if installed != nil {
                    if let overwriteLabel {
                        Button(overwriteLabel) { confirmsOverwrite = true }
                    }
                    if themeStore.settings.uiTheme == theme.id {
                        Text("In use").foregroundStyle(themeStore.mutedTextColor())
                    } else {
                        Button("Use") {
                            failure = themeStore.useTheme(theme.id) ? nil : "Could not save the theme."
                        }
                    }
                } else {
                    Button("Install") { install() }
                }
            }
            .buttonStyle(.plain)
            .foregroundStyle(themeStore.accentColor())
            .disabled(working)
            .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 2), weight: .regular))

            Text(theme.description)
                .foregroundStyle(themeStore.secondaryTextColor())
                .fixedSize(horizontal: false, vertical: true)
            if let failure {
                Text(failure)
                    .foregroundStyle(themeStore.warningColor())
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 3), weight: .regular))
        .padding(10)
        .background(
            themeStore.liftColor(opacity: 0.05),
            in: RoundedRectangle(cornerRadius: themeStore.controlRadius, style: .continuous)
        )
        .confirmationDialog(
            "\(overwriteLabel ?? "") \(theme.name)?", isPresented: $confirmsOverwrite, presenting: overwriteLabel
        ) { label in
            Button(label, role: .destructive) { install() }
        } message: { _ in
            Text("Any changes you made to it are overwritten.")
        }
    }

    private func install() {
        working = true
        failure = nil
        Task {
            failure = await LookbookCatalog.shared.install(theme)
            working = false
            if failure == nil {
                NotificationCenter.default.post(name: .lookReloadConfigRequested, object: "\(theme.name) installed")
            }
        }
    }
}
