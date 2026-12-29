import AppKit
import SwiftUI

/// Raw values are the core's `Tone` codes.
enum BannerStyle: Int32 {
    case success = 0
    case info = 1
    case warning = 2
    case error = 3

    func tone(_ theme: ThemeStore) -> Color {
        switch self {
        case .success: return theme.successColor()
        case .error: return theme.dangerColor()
        case .info: return theme.accentColor()
        case .warning: return theme.warningColor()
        }
    }

    var symbol: String {
        switch self {
        case .success: return "checkmark.circle.fill"
        case .info: return "info.circle.fill"
        case .warning: return "exclamationmark.triangle.fill"
        case .error: return "xmark.octagon.fill"
        }
    }
}

extension View {
    /// The one surface for anything Look says or asks.
    func messageSurface(_ theme: ThemeStore) -> some View {
        let shape = RoundedRectangle(cornerRadius: theme.barRadius, style: .continuous)
        let colors = theme.activeTheme.message
        return
            background(colors.background.color, in: shape)
            .overlay(shape.strokeBorder(colors.border.color, lineWidth: theme.borderLineWidth()))
            .shadow(color: .black.opacity(0.35), radius: 12, y: 4)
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
            Image(systemName: message.style.symbol)
                .foregroundStyle(message.style.tone(themeStore))
            Text(message.text)
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .semibold))
                .foregroundStyle(themeStore.activeTheme.message.text.color)
                .lineLimit(Self.lineLimit)

            if let action = message.action {
                button(action.title, isPrimary: true) { onAction(action) }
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
        .messageSurface(themeStore)
    }

    private func button(_ title: String, isPrimary: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 2), weight: .semibold))
                .foregroundStyle(
                    isPrimary ? themeStore.onAccentColor() : themeStore.activeTheme.message.textSecondary.color
                )
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(
                    isPrimary ? themeStore.accentColor() : themeStore.messageButtonFill(),
                    in: RoundedRectangle(cornerRadius: themeStore.chipRadius, style: .continuous))
        }
        .buttonStyle(.plain)
        .fixedSize()
    }
}
