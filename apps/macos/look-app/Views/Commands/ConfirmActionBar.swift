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

    private var buttonShape: RoundedRectangle {
        RoundedRectangle(cornerRadius: themeStore.chipRadius, style: .continuous)
    }

    var body: some View {
        HStack(spacing: 12) {
            Image(nsImage: request.icon)
                .resizable()
                .scaledToFit()
                .foregroundStyle(themeStore.iconColor(or: .primary))
                .frame(width: 24, height: 24)
            VStack(alignment: .leading, spacing: 2) {
                Text(request.title)
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize), weight: .semibold))
                    .foregroundStyle(themeStore.activeTheme.message.text.color)
                Text(request.detail)
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 2), weight: .regular))
                    .foregroundStyle(themeStore.activeTheme.message.textSecondary.color)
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
                    .background(themeStore.dangerColor(), in: buttonShape)
            }
            .buttonStyle(.plain)
            Button {
                onClose()
            } label: {
                Text("N / No")
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .medium))
                    .foregroundStyle(themeStore.activeTheme.message.text.color)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(themeStore.messageButtonFill(), in: buttonShape)
            }
            .buttonStyle(.plain)
        }
        .padding(10)
        .messageSurface(themeStore)
    }
}
