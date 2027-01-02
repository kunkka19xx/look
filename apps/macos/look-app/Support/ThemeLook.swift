import Foundation

/// One number a theme decides and a `ui_*` key can override.
struct ThemeLookField {
    let key: String
    let setting: WritableKeyPath<ThemeSettings, Double>
    let theme: KeyPath<ResolvedTheme, Double>
    var format = "%.2f"
    /// Kept across a theme switch once the user has set it.
    var isPersonal = false
    /// The color this is a channel of: changing one channel changes them all.
    var color: RGB?

    enum RGB {
        case tint, text, border
    }

    static let all: [ThemeLookField] = [
        ThemeLookField(key: "ui_tint_red", setting: \.tintRed, theme: \.colors.tint.r, color: .tint),
        ThemeLookField(key: "ui_tint_green", setting: \.tintGreen, theme: \.colors.tint.g, color: .tint),
        ThemeLookField(key: "ui_tint_blue", setting: \.tintBlue, theme: \.colors.tint.b, color: .tint),
        ThemeLookField(key: "ui_tint_opacity", setting: \.tintOpacity, theme: \.colors.tint.a),
        ThemeLookField(key: "ui_blur_opacity", setting: \.blurOpacity, theme: \.blurOpacity),
        ThemeLookField(key: "ui_font_size", setting: \.fontSize, theme: \.font.size, format: "%.0f", isPersonal: true),
        ThemeLookField(key: "ui_font_red", setting: \.fontRed, theme: \.colors.text.r, color: .text),
        ThemeLookField(key: "ui_font_green", setting: \.fontGreen, theme: \.colors.text.g, color: .text),
        ThemeLookField(key: "ui_font_blue", setting: \.fontBlue, theme: \.colors.text.b, color: .text),
        ThemeLookField(key: "ui_font_opacity", setting: \.fontOpacity, theme: \.colors.text.a),
        ThemeLookField(
            key: "ui_border_thickness", setting: \.borderThickness, theme: \.shape.borderWidth, isPersonal: true),
        ThemeLookField(key: "ui_border_red", setting: \.borderRed, theme: \.colors.border.r, color: .border),
        ThemeLookField(key: "ui_border_green", setting: \.borderGreen, theme: \.colors.border.g, color: .border),
        ThemeLookField(key: "ui_border_blue", setting: \.borderBlue, theme: \.colors.border.b, color: .border),
        ThemeLookField(key: "ui_border_opacity", setting: \.borderOpacity, theme: \.colors.border.a),
        ThemeLookField(key: "ui_surface_radius", setting: \.surfaceRadius, theme: \.shape.radius, isPersonal: true),
        ThemeLookField(key: "inner_gap", setting: \.innerGap, theme: \.shape.gap, format: "%.0f", isPersonal: true),
    ]

    /// Half a step of the two decimals a value is saved with, plus the rounding
    /// of a theme's hex colours.
    private static let tolerance = 0.0075

    func isChanged(in settings: ThemeSettings, from theme: ResolvedTheme) -> Bool {
        let fields = color == nil ? [self] : Self.all.filter { $0.color == color }
        return fields.contains {
            abs(settings[keyPath: $0.setting] - theme[keyPath: $0.theme]) > Self.tolerance
        }
    }
}

extension ThemeSettings {
    private static let blurMaterialKey = "ui_blur_material"
    private static let fontNameKey = "ui_font_name"

    func changesLook(of theme: ResolvedTheme) -> Bool {
        blurMaterial != theme.surface.material || fontName != theme.font.family
            || ThemeLookField.all.contains { $0.isChanged(in: self, from: theme) }
    }

    mutating func takeLook(of theme: ResolvedTheme) {
        blurMaterial = theme.surface.material
        fontName = theme.font.family
        for field in ThemeLookField.all {
            self[keyPath: field.setting] = theme[keyPath: field.theme]
        }
    }

    /// Takes `next`'s look, keeping the font and shape the user set over
    /// `current` unless `next` names its own, which is to differ from `plain`.
    mutating func switchLook(from current: ResolvedTheme, to next: ResolvedTheme, plain: ResolvedTheme) {
        let mine = self
        takeLook(of: next)
        if mine.fontName != current.font.family, next.font.family == plain.font.family {
            fontName = mine.fontName
        }
        for field in ThemeLookField.all
        where field.isPersonal && field.isChanged(in: mine, from: current)
            && next[keyPath: field.theme] == plain[keyPath: field.theme]
        {
            self[keyPath: field.setting] = mine[keyPath: field.setting]
        }
    }

    /// The same theme in its other appearance: whatever the user changed stays.
    mutating func followLook(from current: ResolvedTheme, to next: ResolvedTheme) {
        let mine = self
        if blurMaterial == current.surface.material { blurMaterial = next.surface.material }
        if fontName == current.font.family { fontName = next.font.family }
        for field in ThemeLookField.all where !field.isChanged(in: mine, from: current) {
            self[keyPath: field.setting] = next[keyPath: field.theme]
        }
    }

    /// Writes only what differs from the theme, so the rest follows its file.
    func saveLook(to lines: inout [String], over theme: ResolvedTheme) {
        func save(_ key: String, _ value: String, isChanged: Bool) {
            if isChanged {
                ConfigFileLines.upsert(&lines, key: key, value: value)
            } else {
                ConfigFileLines.remove(&lines, key: key)
            }
        }
        save(Self.blurMaterialKey, blurMaterial.rawValue, isChanged: blurMaterial != theme.surface.material)
        save(Self.fontNameKey, fontName, isChanged: fontName != theme.font.family)
        for field in ThemeLookField.all {
            save(
                field.key, String(format: field.format, self[keyPath: field.setting]),
                isChanged: field.isChanged(in: self, from: theme))
        }
    }
}
