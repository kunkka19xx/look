import AppKit
import SwiftUI

private typealias KeyCode = AppConstants.Launcher.KeyCode

/// A question that owns the keyboard until it is answered.
struct ConfirmRequest {
    private static let yesKey = "y"
    private static let noKey = "n"
    private static let quitKey = "q"

    let icon: NSImage
    let title: String
    let detail: String
    let onConfirm: () -> Void

    /// Eats every key it does not recognise, so no shortcut acts behind the
    /// question. Cmd+Q is exempt, a prompt must not trap the user.
    func handle(_ event: NSEvent, close: () -> Void) -> NSEvent? {
        let modifiers = event.modifierFlags.intersection([.command, .control, .option])
        let key = event.charactersIgnoringModifiers?.lowercased()
        if modifiers == .command, key == Self.quitKey { return event }
        // A held Enter that opened the question must not answer it too.
        guard modifiers.isEmpty, !event.isARepeat else { return nil }

        if event.keyCode == KeyCode.escape || key == Self.noKey {
            close()
        } else if event.keyCode == KeyCode.returnKey || event.keyCode == KeyCode.keypadEnter
            || key == Self.yesKey
        {
            close()
            onConfirm()
        }
        return nil
    }
}

struct ConfirmActionBar: View {
    let request: ConfirmRequest
    let themeStore: ThemeStore
    let onClose: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            Image(nsImage: request.icon)
                .resizable()
                .frame(width: 24, height: 24)
            VStack(alignment: .leading, spacing: 2) {
                Text(request.title)
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize), weight: .semibold))
                    .foregroundStyle(themeStore.fontColor())
                Text(request.detail)
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 2), weight: .regular))
                    .foregroundStyle(themeStore.mutedTextColor())
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Spacer()
            Button {
                onClose()
                request.onConfirm()
            } label: {
                Text("Y / Yes")
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .medium))
                    .foregroundStyle(themeStore.onDangerColor())
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(themeStore.dangerColor(), in: Capsule())
            }
            .buttonStyle(.plain)
            Button {
                onClose()
            } label: {
                Text("N / No")
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .medium))
                    .foregroundStyle(themeStore.fontColor())
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(themeStore.controlFillColor(), in: Capsule())
            }
            .buttonStyle(.plain)
        }
        .padding(10)
        .background(.ultraThickMaterial, in: RoundedRectangle(cornerRadius: themeStore.barRadius, style: .continuous))
        .background(
            themeStore.controlFillColor(), in: RoundedRectangle(cornerRadius: themeStore.barRadius, style: .continuous)
        )
        .overlay(
            RoundedRectangle(cornerRadius: themeStore.barRadius, style: .continuous)
                .strokeBorder(themeStore.dangerColor().opacity(0.85), lineWidth: 1)
        )
        .shadow(color: .black.opacity(0.35), radius: 12, y: 4)
    }
}
