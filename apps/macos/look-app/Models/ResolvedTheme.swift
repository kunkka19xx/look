import AppKit
import SwiftUI

nonisolated struct ThemeToken: Decodable, Hashable {
    let r: Double
    let g: Double
    let b: Double
    let a: Double

    var color: Color { Color(red: r, green: g, blue: b, opacity: a) }
    var nsColor: NSColor { NSColor(srgbRed: r, green: g, blue: b, alpha: a) }
}

/// Surface a theme paints on. Drives the pinned window/blur appearance and the
/// pane scrims, neither of which can be derived from the tokens.
nonisolated enum ThemeAppearance: String, Decodable {
    case dark
    case light

    init(_ appearance: NSAppearance) {
        self = appearance.bestMatch(from: [.aqua, .darkAqua]) == .aqua ? .light : .dark
    }

    var nsAppearanceName: NSAppearance.Name {
        switch self {
        case .dark: return .darkAqua
        case .light: return .aqua
        }
    }
}

/// `look_themes::Surface`, and the material each one is drawn with here.
nonisolated enum ThemeSurface: String, Decodable {
    case highContrast = "high_contrast"
    case balanced
    case soft
    case subtle
    case glass

    var material: LauncherBlurMaterial {
        switch self {
        case .highContrast: return .hudWindow
        case .balanced: return .menu
        case .soft: return .sidebar
        case .subtle: return .underWindowBackground
        case .glass: return .liquidGlass
        }
    }
}

/// A theme as the core resolved it: every token final.
nonisolated struct ResolvedTheme: Decodable {
    struct Colors: Decodable {
        let tint: ThemeToken
        let text: ThemeToken
        let textSecondary: ThemeToken
        let textMuted: ThemeToken
        let border: ThemeToken
        let divider: ThemeToken
        let panel: ThemeToken
        let control: ThemeToken
        let selection: ThemeToken
        let accent: ThemeToken
        let onAccent: ThemeToken
        let success: ThemeToken
        let warning: ThemeToken
        let danger: ThemeToken
        let onSuccess: ThemeToken
        let onWarning: ThemeToken
        let onDanger: ThemeToken

        enum CodingKeys: String, CodingKey {
            case tint, text, border, divider, panel, control, selection, accent, success, warning, danger
            case textSecondary = "text_secondary"
            case textMuted = "text_muted"
            case onAccent = "on_accent"
            case onSuccess = "on_success"
            case onWarning = "on_warning"
            case onDanger = "on_danger"
        }
    }

    struct Syntax: Decodable, Hashable {
        let keyword: ThemeToken
        let string: ThemeToken
        let comment: ThemeToken
        let number: ThemeToken
    }

    /// The window's colour when it is not the flat tint.
    struct Gradient: Decodable {
        let colors: [ThemeToken]
        /// Degrees clockwise from straight up, as in CSS.
        let angle: Double
    }

    /// The solid surfaces of the command screens.
    struct Command: Decodable {
        let background: ThemeToken
        let panel: ThemeToken
    }

    /// The banner and the confirm bar.
    struct Message: Decodable {
        let background: ThemeToken
        let border: ThemeToken
        let text: ThemeToken
        let textSecondary: ThemeToken

        enum CodingKeys: String, CodingKey {
            case background, border, text
            case textSecondary = "text_secondary"
        }
    }

    struct Font: Decodable {
        /// The core's name for the system's own fixed-width face.
        static let systemMono = "SF Mono"

        let family: String
        let mono: String
        let size: Double
    }

    struct Shape: Decodable {
        let radius: Double
        let borderWidth: Double
        let gap: Double

        enum CodingKeys: String, CodingKey {
            case radius, gap
            case borderWidth = "border_width"
        }
    }

    /// The selected row. Its fill is `Colors.selection`.
    struct Selection: Decodable {
        enum Style: String, Decodable {
            case filled, outline, bar
        }

        let style: Style
        /// The outline, or the bar.
        let border: ThemeToken
        let text: ThemeToken
        let textMuted: ThemeToken

        enum CodingKeys: String, CodingKey {
            case style, border, text
            case textMuted = "text_muted"
        }
    }

    /// Only what the theme names; Look's own icon stands for the rest.
    struct Icons: Decodable {
        enum Source: Decodable, Hashable {
            case symbol(String)
            /// A file the core found inside the theme's folder.
            case image(path: String)

            private enum CodingKeys: String, CodingKey {
                case symbol, image
            }

            init(from decoder: Decoder) throws {
                let container = try decoder.container(keyedBy: CodingKeys.self)
                if let symbol = try container.decodeIfPresent(String.self, forKey: .symbol) {
                    self = .symbol(symbol)
                } else {
                    self = .image(path: try container.decode(String.self, forKey: .image))
                }
            }
        }

        enum Weight: String, Decodable {
            case thin, light, regular, medium, semibold, bold

            var font: SwiftUI.Font.Weight {
                switch self {
                case .thin: return .thin
                case .light: return .light
                case .regular: return .regular
                case .medium: return .medium
                case .semibold: return .semibold
                case .bold: return .bold
                }
            }

            var symbol: NSFont.Weight {
                switch self {
                case .thin: return .thin
                case .light: return .light
                case .regular: return .regular
                case .medium: return .medium
                case .semibold: return .semibold
                case .bold: return .bold
                }
            }
        }

        let color: ThemeToken?
        /// Behind a symbol that stands where an app's icon would.
        let tile: ThemeToken?
        let weight: Weight?
        let named: [String: Source]
        /// By bundle identifier, lowercased.
        let apps: [String: Source]
        /// By extension, or `folder` and `file`, lowercased.
        let files: [String: Source]
    }

    let id: String
    let appearance: ThemeAppearance
    let surface: ThemeSurface
    let blurOpacity: Double
    let colors: Colors
    let gradient: Gradient?
    let syntax: Syntax
    let message: Message
    let command: Command
    let font: Font
    let shape: Shape
    let selection: Selection
    let icons: Icons

    enum CodingKeys: String, CodingKey {
        case id, appearance, surface, colors, gradient, syntax, message, command, font, shape, selection, icons
        case blurOpacity = "blur_opacity"
    }
}

/// One theme as the picker lists it.
nonisolated struct ThemeInfo: Decodable, Identifiable {
    static let customID = "custom"

    let id: String
    let name: String
    let surface: ThemeSurface
    let builtin: Bool
    /// Where an installed theme lives; nil for a built-in.
    let folder: String?
    /// The lookbook version installed; nil for a theme from elsewhere.
    let hash: String?
    let hidden: Bool

    @MainActor var isSupported: Bool { surface.material.isSupported }

    /// Title in Settings, flagging a theme this OS cannot render.
    @MainActor var pickerTitle: String {
        isSupported ? name : "\(name) \(AppConstants.ThemeUI.unsupportedSuffix)"
    }
}

nonisolated struct ThemeListing: Decodable {
    let themes: [ThemeInfo]
    let warnings: [String]
}

nonisolated struct ThemeInstalled: Decodable {
    let warnings: [String]
    /// Why nothing was installed.
    let problem: String?
}

extension ResolvedTheme {
    /// Readable, if plain, should the core ever fail to answer.
    static let unavailable: ResolvedTheme = {
        let ink = ThemeToken(r: 1, g: 1, b: 1, a: 1)
        let fill = ThemeToken(r: 0.2, g: 0.2, b: 0.2, a: 1)
        let settings = ThemeSettings.default
        return ResolvedTheme(
            id: ThemeInfo.customID, appearance: .dark, surface: .highContrast, blurOpacity: settings.blurOpacity,
            colors: Colors(
                tint: fill, text: ink, textSecondary: ink, textMuted: ink, border: ink, divider: ink, panel: fill,
                control: fill, selection: fill, accent: ink, onAccent: fill, success: ink, warning: ink, danger: ink,
                onSuccess: fill, onWarning: fill, onDanger: fill),
            gradient: nil,
            syntax: Syntax(keyword: ink, string: ink, comment: ink, number: ink),
            message: Message(background: fill, border: ink, text: ink, textSecondary: ink),
            command: Command(background: fill, panel: fill),
            font: Font(family: settings.fontName, mono: Font.systemMono, size: settings.fontSize),
            shape: Shape(radius: settings.surfaceRadius, borderWidth: settings.borderThickness, gap: settings.innerGap),
            selection: Selection(style: .filled, border: ink, text: ink, textMuted: ink),
            icons: Icons(color: nil, tile: nil, weight: nil, named: [:], apps: [:], files: [:]))
    }()
}
