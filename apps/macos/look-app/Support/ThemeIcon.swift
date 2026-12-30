import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// An icon Look draws itself. The raw value is its key under a theme's
/// `[icons]`; the names are `look_themes::ICONS`.
enum ThemeIcon: String {
    case search, command, breadcrumb, ai, clipboard, web, action, phone, video, chat
    case shell, calculator, kill, system, pomo, todo, speed
    case success, info, warning, error
    case clock, bluetooth, wifi, awake, battery, uptime, mic, restart, shutdown, screensaver
    case music, play, pause, previous, next
    case darkMode = "dark_mode"
    case lightMode = "light_mode"
    case awakeOff = "awake_off"
    case batteryCharging = "battery_charging"
    case micMuted = "mic_muted"

    /// Drawn when the theme names nothing, or something macOS cannot draw.
    var symbol: String {
        switch self {
        case .search: return "magnifyingglass"
        case .command, .shell: return "terminal"
        case .breadcrumb: return "chevron.right"
        case .ai: return "sparkles"
        case .clipboard: return "doc.on.clipboard"
        case .web: return "globe"
        case .action: return "bolt.fill"
        case .phone: return "phone.fill"
        case .video: return "video.fill"
        case .chat: return "message.fill"
        case .calculator: return "function"
        case .kill: return "xmark.circle"
        case .system: return "info.circle"
        case .pomo: return "timer"
        case .todo: return "checklist"
        case .speed: return "speedometer"
        case .success: return "checkmark.circle.fill"
        case .info: return "info.circle.fill"
        case .warning: return "exclamationmark.triangle.fill"
        case .error: return "xmark.octagon.fill"
        case .clock: return "clock"
        case .bluetooth: return "antenna.radiowaves.left.and.right"
        case .wifi: return "wifi"
        case .darkMode: return "moon.fill"
        case .lightMode: return "sun.max.fill"
        case .awake: return "cup.and.saucer.fill"
        case .awakeOff: return "cup.and.saucer"
        case .battery: return "battery.100"
        case .batteryCharging: return "battery.100.bolt"
        case .uptime: return "clock.arrow.circlepath"
        case .mic: return "mic.fill"
        case .micMuted: return "mic.slash.fill"
        case .restart: return "arrow.clockwise"
        case .shutdown: return "power"
        case .screensaver: return "display"
        case .music: return "music.note"
        case .play: return "play.fill"
        case .pause: return "pause.fill"
        case .previous: return "backward.fill"
        case .next: return "forward.fill"
        }
    }
}

extension AppCommand {
    var icon: ThemeIcon {
        switch id {
        case AppConstants.Launcher.Command.calc: return .calculator
        case AppConstants.Launcher.Command.kill: return .kill
        case AppConstants.Launcher.Command.sys: return .system
        case AppConstants.Launcher.Command.pomo: return .pomo
        case AppConstants.Launcher.Command.todo: return .todo
        case AppConstants.Launcher.Command.speed: return .speed
        default: return .shell
        }
    }
}

extension ThemeStore {
    /// The theme's own image or symbol for `icon`; nil leaves it to Look.
    func namedIcon(_ icon: ThemeIcon) -> NSImage? {
        guard let source = activeTheme.icons.named[icon.rawValue] else { return nil }
        return themeImage(source)
    }

    /// `icon` for a view that draws an `NSImage`, as the result rows do.
    func iconImage(_ icon: ThemeIcon) -> NSImage {
        namedIcon(icon) ?? themeImage(.symbol(icon.symbol)) ?? NSWorkspace.shared.icon(for: .plainText)
    }

    /// The colour of an icon at rest. One that shows a state (on, muted, about
    /// to restart) keeps the state's colour.
    func iconColor(or usual: Color) -> Color {
        activeTheme.icons.color?.color ?? usual
    }

    /// What the theme on screen names and macOS cannot draw.
    func iconWarnings() -> [String] {
        let theme = activeTheme
        return theme.icons.named.sorted { $0.key < $1.key }.compactMap { name, source in
            guard themeImage(source) == nil else { return nil }
            switch source {
            case .symbol(let symbol): return "\(theme.id): icons.\(name): macOS has no symbol '\(symbol)'"
            case .image: return "\(theme.id): icons.\(name): not an image macOS can read"
            }
        }
    }
}

/// One of Look's icons as the theme has it. An image keeps its own colours.
struct ThemeIconView: View {
    let icon: ThemeIcon
    let themeStore: ThemeStore
    /// Nil takes the size of the text around it.
    var size: CGFloat?
    var weight: Font.Weight = .regular

    private static let imageSizeBesideText: CGFloat = 16

    var body: some View {
        if case .image = themeStore.activeTheme.icons.named[icon.rawValue], let image = themeStore.namedIcon(icon) {
            Image(nsImage: image)
                .resizable()
                .scaledToFit()
                .frame(width: size ?? Self.imageSizeBesideText, height: size ?? Self.imageSizeBesideText)
        } else if let size {
            Image(systemName: symbol)
                .font(.system(size: size, weight: themeStore.activeTheme.icons.weight?.font ?? weight))
        } else {
            Image(systemName: symbol)
                .fontWeight(themeStore.activeTheme.icons.weight?.font)
        }
    }

    private var symbol: String {
        guard case .symbol(let name) = themeStore.activeTheme.icons.named[icon.rawValue],
            themeStore.namedIcon(icon) != nil
        else { return icon.symbol }
        return name
    }
}
