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

/// What a theme looks a path's icon up by.
enum ThemeFileKind {
    case app(bundleID: String)
    case folder
    case file(pathExtension: String)
    /// Keeps the icon macOS gives it.
    case system

    static let folderKey = "folder"
    static let otherFileKey = "file"

    private static let appExtension = "app"

    init(path: String) {
        let url = URL(fileURLWithPath: path)
        let pathExtension = url.pathExtension.lowercased()
        let about = try? url.resourceValues(forKeys: [.isDirectoryKey, .isPackageKey])
        if pathExtension == Self.appExtension {
            self = Bundle(url: url)?.bundleIdentifier.map { .app(bundleID: $0) } ?? .system
        } else if DeleteTargetLogic.isTrashPath(path, homeDirectory: NSHomeDirectory()) {
            self = .system
        } else if about?.isDirectory == true, about?.isPackage != true {
            self = .folder
        } else {
            self = .file(pathExtension: pathExtension)
        }
    }
}

extension ThemeStore {
    /// The icon of the app, file or folder at `path`.
    func fileIcon(forPath path: String) -> NSImage {
        themedFileIcon(forPath: path) ?? RowIconCache.icon(forFile: path)
    }

    private func themedFileIcon(forPath path: String) -> NSImage? {
        let icons = activeTheme.icons
        guard !path.isEmpty, !(icons.apps.isEmpty && icons.files.isEmpty) else { return nil }
        switch fileKind(ofPath: path) {
        case .app(let bundleID): return namedAppIcon(bundleID)
        case .folder: return icons.files[ThemeFileKind.folderKey].flatMap(themeImage)
        case .file(let pathExtension):
            return (icons.files[pathExtension] ?? icons.files[ThemeFileKind.otherFileKey]).flatMap(themeImage)
        case .system: return nil
        }
    }

    /// The theme's own icon for an app; nil leaves it to macOS.
    func namedAppIcon(_ bundleID: String?) -> NSImage? {
        guard let bundleID else { return nil }
        return activeTheme.icons.apps[bundleID.lowercased()].flatMap(themeImage)
    }

    func processIcon(forPID pid: Int32) -> NSImage {
        namedProcessIcon(forPID: pid) ?? LauncherProcessFeature.icon(forPID: pid)
    }

    func namedProcessIcon(forPID pid: Int32) -> NSImage? {
        guard !activeTheme.icons.apps.isEmpty else { return nil }
        return namedAppIcon(NSRunningApplication(processIdentifier: pid)?.bundleIdentifier)
    }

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
        let icons = theme.icons
        let everyIcon =
            icons.named.map { ($0.key, $0.value) }
            + icons.apps.map { ("apps.\($0.key)", $0.value) }
            + icons.files.map { ("files.\($0.key)", $0.value) }
        return everyIcon.sorted { $0.0 < $1.0 }.compactMap { name, source in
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
    @ObservedObject var themeStore: ThemeStore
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

/// An app's, file's or row's icon. A symbol takes the theme's colour, and its
/// tile when it has one; a real icon is drawn as it is.
struct ThemedImage: View {
    let image: NSImage
    let size: CGFloat
    @ObservedObject var themeStore: ThemeStore
    /// A symbol's colour until the theme names one.
    var usual: Color = .primary
    var isSharp = false
    /// Chosen by a user's own block, so it wears the theme's tile as a symbol does.
    var isDeclared = false

    /// macOS leaves a margin around an app's icon, so the tile leaves one too.
    private enum Tile {
        static let scale: CGFloat = 0.84
        static let symbolScale: CGFloat = 0.54
        /// A picture is busier than a symbol, so it gets more of the tile.
        static let pictureScale: CGFloat = 0.64
        static let cornerScale: CGFloat = 0.22
    }

    var body: some View {
        let tile = image.isTemplate || isDeclared ? themeStore.activeTheme.icons.tile : nil
        let imageSize = tile == nil ? size : size * (image.isTemplate ? Tile.symbolScale : Tile.pictureScale)
        let tileSize = size * Tile.scale
        (isSharp ? Image(nsImage: image).interpolation(.high) : Image(nsImage: image))
            .resizable()
            .scaledToFit()
            .foregroundStyle(themeStore.iconColor(or: usual))
            .frame(width: imageSize, height: imageSize)
            .frame(width: size, height: size)
            .background {
                if let tile {
                    RoundedRectangle(cornerRadius: tileSize * Tile.cornerScale, style: .continuous)
                        .fill(tile.color)
                        .frame(width: tileSize, height: tileSize)
                }
            }
    }
}
