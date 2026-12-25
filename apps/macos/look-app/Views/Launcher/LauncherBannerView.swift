import AppKit
import SwiftUI

/// Raw values are the core's `Tone` codes.
enum BannerStyle: Int32 {
    case success = 0
    case info = 1
    case warning = 2
    case error = 3

    /// Theme colours, not fixed ones: a translucent `.blue` under the
    /// theme's own text colour left "Bluetooth off" cream on pale blue.
    func background(_ theme: ThemeStore) -> Color {
        switch self {
        case .success: return theme.successColor()
        case .error: return theme.dangerColor()
        case .info: return theme.accentColor()
        case .warning: return theme.warningColor()
        }
    }

    /// Paired with the fill, so the text reads on it in every theme.
    func foreground(_ theme: ThemeStore) -> Color {
        switch self {
        case .success: return theme.onSuccessColor()
        case .error: return theme.onDangerColor()
        case .info: return theme.onAccentColor()
        case .warning: return theme.onWarningColor()
        }
    }
}

struct LauncherMessage {
    struct Action {
        let title: String
        let run: () -> Void
    }

    let id = UUID()
    let text: String
    let style: BannerStyle
    let copyText: String?
    let action: Action?
    /// Nil stays until replaced or dismissed.
    let seconds: Double?

    init(
        _ text: String, style: BannerStyle = .info, copyText: String? = nil, action: Action? = nil,
        stays: Bool = false
    ) {
        self.text = text
        self.style = style
        self.copyText = copyText ?? (EngineBridge.messageOffersCopy(style) ? text : nil)
        self.action = action
        seconds = stays ? nil : EngineBridge.messageSeconds(style, hasAction: action != nil)
    }

    var offersDismiss: Bool { copyText != nil || action != nil || seconds == nil }
}

struct LauncherBannerView: View {
    private static let lineLimit = 2

    let message: LauncherMessage
    let themeStore: ThemeStore
    let onAction: (LauncherMessage.Action) -> Void
    let onDismiss: () -> Void

    @State private var copied = false

    var body: some View {
        HStack(spacing: 8) {
            Text(message.text)
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .semibold))
                .foregroundStyle(message.style.foreground(themeStore))
                .lineLimit(Self.lineLimit)

            if let action = message.action {
                button(action.title) { onAction(action) }
            }
            if let copyText = message.copyText {
                button(copied ? "Copied" : "Copy") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(copyText, forType: .string)
                    copied = true
                }
            }
            if message.offersDismiss {
                button("Dismiss", action: onDismiss)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(message.style.background(themeStore), in: Capsule())
    }

    private func button(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 2), weight: .semibold))
                .foregroundStyle(themeStore.fontColor())
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(themeStore.surfaceFill(), in: Capsule())
        }
        .buttonStyle(.plain)
        .fixedSize()
    }
}
