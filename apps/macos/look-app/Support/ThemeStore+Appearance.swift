import SwiftUI

extension ThemeStore {
    /// Bases for the opaque command-mode surfaces. Dark adds the tint to a
    /// near-black base; on paper that would clip past white, so light mixes.
    private enum CommandSurface {
        static let darkBackgroundBase = 0.18
        static let darkBackgroundBlueBase = 0.20
        static let darkPanelBase = 0.13
        static let darkPanelBlueBase = 0.15
        static let lightBackgroundBase = 0.94
        static let lightPanelBase = 0.87
        static let tintWeight = 0.25
    }

    // MARK: - Appearance Tokens

    func fontColor(opacityMultiplier: Double = 1.0) -> Color {
        let alpha = min(1, max(0, settings.fontOpacity * opacityMultiplier))
        return Color(red: settings.fontRed, green: settings.fontGreen, blue: settings.fontBlue, opacity: alpha)
    }

    func secondaryTextColor() -> Color { activeTheme.colors.textSecondary.color }

    /// The bottom hint line and the copyright beside it read as one quiet strip.
    func hintTextColor() -> Color {
        fontColor(opacityMultiplier: 0.5)
    }

    func mutedTextColor() -> Color { activeTheme.colors.textMuted.color }

    /// Muted everywhere except on glass. Glass keeps whatever is on the desktop
    /// visible through it, so the dimmest text in the app loses against a white
    /// document. Steps up to secondary there.
    func placeholderTextColor() -> Color {
        settings.blurMaterial.rendersGlass ? secondaryTextColor() : mutedTextColor()
    }

    func panelFillColor() -> Color { activeTheme.colors.panel.color }

    func controlFillColor() -> Color { activeTheme.colors.control.color }

    /// A plate drawn inside an already-materialized panel: chat bubbles, the
    /// thinking/stop bars, note pills, key caps. Scaled per material so Liquid
    /// Glass keeps refracting instead of being covered by stacked fills.
    func surfaceFill(_ opacity: Double = 1) -> Color {
        controlFillColor().opacity(surfaceOpacity(opacity))
    }

    /// The scaled opacity itself, for surfaces that need their own colour (the
    /// code block's darkening plate) rather than the control fill.
    func surfaceOpacity(_ opacity: Double) -> Double {
        min(1, max(0, opacity * settings.blurMaterial.surfaceOpacityScale))
    }

    func dividerColor() -> Color { activeTheme.colors.divider.color }

    func selectionFillColor() -> Color { activeTheme.colors.selection.color }

    func accentColor() -> Color { activeTheme.colors.accent.color }

    func onAccentColor() -> Color { activeTheme.colors.onAccent.color }

    func successColor() -> Color { activeTheme.colors.success.color }

    func onSuccessColor() -> Color { activeTheme.colors.onSuccess.color }

    func warningColor() -> Color { activeTheme.colors.warning.color }

    func onWarningColor() -> Color { activeTheme.colors.onWarning.color }

    func dangerColor() -> Color { activeTheme.colors.danger.color }

    func onDangerColor() -> Color { activeTheme.colors.onDanger.color }

    /// A neutral button on a message: a wash of the message's own text, so the
    /// label reads whatever the theme picks for either.
    func messageButtonFill() -> Color {
        activeTheme.message.text.color.opacity(Self.messageButtonOpacity)
    }

    private static let messageButtonOpacity = 0.12

    // Command-mode panels render against an opaque backdrop (no
    // visualEffect blur, no bg image) so we need solid theme-derived
    // colors. Both the outer backdrop and the inner card colors share
    // the same tint contribution so they read as one continuous surface
    // - the card is just a few points darker, like a subtle recess.

    func commandModeBackgroundColor() -> Color {
        commandSurfaceColor(
            darkBase: CommandSurface.darkBackgroundBase,
            darkBlueBase: CommandSurface.darkBackgroundBlueBase,
            lightBase: CommandSurface.lightBackgroundBase
        )
    }

    func commandModePanelColor() -> Color {
        commandSurfaceColor(
            darkBase: CommandSurface.darkPanelBase,
            darkBlueBase: CommandSurface.darkPanelBlueBase,
            lightBase: CommandSurface.lightPanelBase
        )
    }

    /// Wash that seats a pane on the backdrop: darkens on dark, lightens on paper.
    func scrimColor(opacity: Double) -> Color {
        switch themeAppearance() {
        case .dark:
            return .black.opacity(opacity)
        case .light:
            return .white.opacity(opacity)
        }
    }

    /// The inverse of `scrimColor`, for chips and badges that must stand off
    /// the backdrop: white on dark, ink on paper.
    func liftColor(opacity: Double) -> Color {
        switch themeAppearance() {
        case .dark:
            return .white.opacity(opacity)
        case .light:
            return .black.opacity(opacity)
        }
    }

    func themeAppearance() -> ThemeAppearance {
        activeTheme.appearance
    }

    func showsChristmasDecorations() -> Bool {
        settings.christmasDecorations
    }

    /// White on a dark theme; the muted text colour on a light one, where
    /// white snow would vanish into the panel.
    func snowColor() -> Color {
        themeAppearance() == .dark ? .white : mutedTextColor()
    }

    /// Bokeh only over a dark theme.
    func showsBokeh() -> Bool {
        settings.christmasDecorations && themeAppearance() == .dark
    }

    /// Scales a surface's resting corner radius. One user setting for every
    /// surface, so they cannot disagree with each other.
    func surfaceCornerRadius(_ base: CGFloat) -> CGFloat {
        base * CGFloat(settings.surfaceRadius)
    }

    /// `AppConstants.Radius` at the user's scale. Surfaces take these rather
    /// than scaling a base themselves.
    var panelRadius: CGFloat { surfaceCornerRadius(AppConstants.Radius.panel) }
    var tileRadius: CGFloat { surfaceCornerRadius(AppConstants.Radius.tile) }
    var barRadius: CGFloat { surfaceCornerRadius(AppConstants.Radius.bar) }
    var controlRadius: CGFloat { surfaceCornerRadius(AppConstants.Radius.control) }
    var chipRadius: CGFloat { surfaceCornerRadius(AppConstants.Radius.chip) }
    var microRadius: CGFloat { surfaceCornerRadius(AppConstants.Radius.micro) }

    func borderColor() -> Color {
        Color(
            red: settings.borderRed,
            green: settings.borderGreen,
            blue: settings.borderBlue,
            opacity: settings.borderOpacity
        )
    }

    func borderLineWidth() -> CGFloat {
        CGFloat(max(0, settings.borderThickness))
    }

    // MARK: - Theme Resolution

    /// Offered in Settings on this machine, plus `current` even when hidden or
    /// not drawable here. See `LauncherBlurMaterial.options(including:)`.
    func themeOptions(including current: String) -> [ThemeInfo] {
        themes.filter { $0.id == current || ($0.isSupported && !$0.hidden) }
    }

    /// Takes the theme's look. What it leaves at the default (Kindle alone names
    /// a font) stays as the user has it.
    func applyTheme(_ id: String) {
        guard id != ThemeInfo.customID else {
            // Custom owns no palette: clearing the name is what makes the
            // semantic tokens fall back to being derived from the user's colors.
            settings.themeName = ""
            return
        }
        let theme = plainTheme(id)
        let base = plainTheme(ThemeInfo.customID)
        var next = settings
        next.themeName = theme.id
        next.tintRed = theme.colors.tint.r
        next.tintGreen = theme.colors.tint.g
        next.tintBlue = theme.colors.tint.b
        next.tintOpacity = theme.colors.tint.a
        next.blurMaterial = theme.surface.material
        next.blurOpacity = theme.blurOpacity
        next.fontRed = theme.colors.text.r
        next.fontGreen = theme.colors.text.g
        next.fontBlue = theme.colors.text.b
        next.fontOpacity = theme.colors.text.a
        next.borderRed = theme.colors.border.r
        next.borderGreen = theme.colors.border.g
        next.borderBlue = theme.colors.border.b
        next.borderOpacity = theme.colors.border.a
        if theme.font.family != base.font.family { next.fontName = theme.font.family }
        if theme.font.size != base.font.size { next.fontSize = theme.font.size }
        if theme.shape.radius != base.shape.radius { next.surfaceRadius = theme.shape.radius }
        if theme.shape.borderWidth != base.shape.borderWidth { next.borderThickness = theme.shape.borderWidth }
        if theme.shape.gap != base.shape.gap { next.innerGap = theme.shape.gap }
        settings = next
    }

    /// The theme the settings name, else the built-in whose look they match: a
    /// config from before `ui_theme` spells one out in `ui_*` keys alone.
    func detectTheme(for settings: ThemeSettings) -> String {
        let named = plainTheme(settings.themeName).id
        guard named == ThemeInfo.customID else { return named }
        return themes.first {
            $0.builtin && $0.id != ThemeInfo.customID && Self.matches(plainTheme($0.id), settings)
        }?.id ?? ThemeInfo.customID
    }

    /// Ignores the font: picking another typeface must not drop Liquid to Custom.
    private static func matches(_ theme: ResolvedTheme, _ settings: ThemeSettings) -> Bool {
        let tolerance = 0.01
        let look = LookChannels(settings)
        let own = [theme.colors.tint, theme.colors.text, theme.colors.border].flatMap { [$0.r, $0.g, $0.b, $0.a] }
        return settings.blurMaterial == theme.surface.material
            && abs(settings.blurOpacity - theme.blurOpacity) <= tolerance
            && zip(own, look.values).allSatisfy { abs($0 - $1) <= tolerance }
    }

    private func commandSurfaceColor(darkBase: Double, darkBlueBase: Double, lightBase: Double) -> Color {
        switch themeAppearance() {
        case .dark:
            return Color(
                .sRGB,
                red: darkBase + settings.tintRed * CommandSurface.tintWeight,
                green: darkBase + settings.tintGreen * CommandSurface.tintWeight,
                blue: darkBlueBase + settings.tintBlue * CommandSurface.tintWeight,
                opacity: 1.0
            )
        case .light:
            return Color(
                .sRGB,
                red: mixedWithTint(lightBase, settings.tintRed),
                green: mixedWithTint(lightBase, settings.tintGreen),
                blue: mixedWithTint(lightBase, settings.tintBlue),
                opacity: 1.0
            )
        }
    }

    private func mixedWithTint(_ base: Double, _ tint: Double) -> Double {
        base * (1 - CommandSurface.tintWeight) + tint * CommandSurface.tintWeight
    }
}
