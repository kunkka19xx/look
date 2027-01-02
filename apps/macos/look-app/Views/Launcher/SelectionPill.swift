import SwiftUI

/// THE selection pill, shared by every keyboard-navigable list (results,
/// conversations) so a selected row looks the same wherever it appears. It had
/// drifted: the conversation list drew its own accent wash with no border and a
/// hardcoded corner, which read as a different control from the results list.
///
/// One pill per list, moved between rows by `matchedGeometryEffect`: it GLIDES
/// when the selection change is wrapped in `Motion.Selection.glide` (keyboard
/// nav) and snaps otherwise (click, list refresh).
struct SelectionPill: View {
    let themeStore: ThemeStore
    let namespace: Namespace.ID
    /// One id per list. Two lists on screen must not share one, or the pill
    /// tries to fly between them.
    var geometryID: String = Motion.Selection.geometryID
    /// The one-shot zoom as a row takes the selection.
    var zoomed: Bool = false

    var body: some View {
        SelectionBackground(themeStore: themeStore, cornerRadius: themeStore.controlRadius)
            .matchedGeometryEffect(id: geometryID, in: namespace)
            .scaleEffect(zoomed ? Motion.Selection.pillZoomScale : 1)
    }
}

/// The selected row's background in the theme's style, also for lists without
/// the gliding pill.
struct SelectionBackground: View {
    let themeStore: ThemeStore
    let cornerRadius: CGFloat
    /// A short row: a filled one goes without a border, and the bar fits it.
    var isCompact = false

    private enum Metrics {
        static let borderWidth: CGFloat = 1
        static let outlineWidth: CGFloat = 1.5
        static let barWidth: CGFloat = 3
        /// Clear of the rounded corners.
        static let barInset: CGFloat = 10
        static let compactBarInset: CGFloat = 6
        static let barLeading: CGFloat = 4
    }

    private var selection: ResolvedTheme.Selection { themeStore.activeTheme.selection }

    private var outlineWidth: CGFloat {
        switch selection.style {
        case .filled: return isCompact ? 0 : Metrics.borderWidth
        case .outline: return Metrics.outlineWidth
        case .bar: return 0
        }
    }

    var body: some View {
        RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
            .fill(selection.style == .outline ? .clear : themeStore.selectionFillColor())
            .overlay {
                if outlineWidth > 0 {
                    RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                        .stroke(selection.border.color, lineWidth: outlineWidth)
                }
            }
            .overlay(alignment: .leading) {
                if selection.style == .bar {
                    Capsule()
                        .fill(selection.border.color)
                        .frame(width: Metrics.barWidth)
                        .padding(.vertical, isCompact ? Metrics.compactBarInset : Metrics.barInset)
                        .padding(.leading, Metrics.barLeading)
                }
            }
    }
}

/// How a row shows selection: the shared pill plus the one-shot zoom. A
/// `ViewModifier` because the zoom needs `@State`, which an inline `ForEach`
/// body cannot hold.
private struct SelectionPillModifier: ViewModifier {
    let isSelected: Bool
    let themeStore: ThemeStore
    let namespace: Namespace.ID
    let geometryID: String

    @State private var zoomed = false
    /// Bumped on every zoom and on deselect, so a pending reset belonging to an
    /// earlier zoom cannot cut short a newer one (arrow away and back fast).
    @State private var generation = 0
    @Environment(\.reducesMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content
            // Published downward so a row's own content can move with it.
            .environment(\.isSelectionZoomed, zoomed)
            .background {
                if isSelected {
                    SelectionPill(
                        themeStore: themeStore,
                        namespace: namespace,
                        geometryID: geometryID,
                        zoomed: zoomed)
                }
            }
            // No `.animation(_:value:)` here: per-row it fires on every
            // neighbour as the selection passes, flickering the whole list.
            .onChange(of: isSelected) { _, selected in
                guard selected else {
                    generation &+= 1
                    zoomed = false
                    return
                }
                guard !reduceMotion else { return }
                generation &+= 1
                let mine = generation
                withAnimation(Motion.Selection.zoomIn) { zoomed = true }
                DispatchQueue.main.asyncAfter(deadline: .now() + Motion.Selection.zoomInSeconds) {
                    guard mine == generation else { return }
                    withAnimation(Motion.Selection.zoomOut) { zoomed = false }
                }
            }
    }
}

private struct SelectionZoomedKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// True during the one-shot zoom of the newly selected row.
    var isSelectionZoomed: Bool {
        get { self[SelectionZoomedKey.self] }
        set { self[SelectionZoomedKey.self] = newValue }
    }
}

extension View {
    /// Marks this row as the selected one. `geometryID` is per list: two lists
    /// on screen sharing one would make the pill fly between them.
    func selectionPill(
        isSelected: Bool,
        themeStore: ThemeStore,
        namespace: Namespace.ID,
        geometryID: String = Motion.Selection.geometryID
    ) -> some View {
        modifier(
            SelectionPillModifier(
                isSelected: isSelected,
                themeStore: themeStore,
                namespace: namespace,
                geometryID: geometryID))
    }
}
