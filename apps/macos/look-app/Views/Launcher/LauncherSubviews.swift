import AppKit
import SwiftUI

struct SearchInputBar: View {
    @Binding var text: String
    @Binding var isCommandMode: Bool
    let isQueryFocused: FocusState<Bool>.Binding
    let activeCommand: AppCommand?
    let themeStore: ThemeStore
    /// AI mode (`>`): sparkles icon + its own placeholder, no prefix needed.
    var isAIMode: Bool = false
    /// When false the field draws no background of its own - used when it lives
    /// inside a shared top-row pane that already supplies one, so the search
    /// input and running-apps icons read as a single unified bar.
    var showsBackground: Bool = true
    /// Changes each time the launcher opens, replaying the spawn cascade.
    var revealToken: UInt64 = 0
    /// Where a drill-down is, shown as a leading chip.
    var breadcrumb: String?
    let onSubmit: () -> Void
    let onExitCommandMode: () -> Void

    private enum Layout {
        /// Matches where `NSTextField` starts drawing its own text, so the
        /// placeholder does not shift sideways as soon as you type.
        static let placeholderLeadingInset: CGFloat = 2
        static let snowman = "☃️"
        /// A touch larger than the glass it replaces, so the emoji's detail reads.
        static let snowmanFontSize: CGFloat = 17
    }

    /// Plain search with the decorations on: the other icons say
    /// which mode the bar is in, so they stay.
    private var showsSnowman: Bool {
        breadcrumb == nil && !isCommandMode && !isAIMode && themeStore.showsChristmasDecorations()
    }

    /// Command mode wins the bar's identity (see the icon below), so the badge
    /// steps aside rather than sitting next to the `/command` capsule.
    private var showsBetaBadge: Bool { isAIMode && !isCommandMode }

    @ViewBuilder
    private var snowman: some View {
        let glyph = Text(Layout.snowman)
            .font(.system(size: Layout.snowmanFontSize))
            .accessibilityHidden(true)
        if reducesMotion {
            glyph
        } else {
            glyph.keyframeAnimator(initialValue: Motion.Snowman.Pose(), trigger: revealToken) { content, pose in
                content
                    .scaleEffect(pose.scale)
                    .rotationEffect(.degrees(pose.angle))
            } keyframes: { _ in
                KeyframeTrack(\.scale) {
                    SpringKeyframe(Motion.Snowman.peakScale, duration: Motion.Snowman.zoomInSeconds)
                    SpringKeyframe(1, duration: Motion.Snowman.settleSeconds)
                }
                KeyframeTrack(\.angle) {
                    for angle in Motion.Snowman.shakeAngles {
                        LinearKeyframe(angle, duration: Motion.Snowman.shakeStepSeconds)
                    }
                }
            }
        }
    }

    private var placeholderText: String {
        if breadcrumb != nil {
            return "Filter, or Esc to go back"
        }
        if isCommandMode {
            return activeCommand?.placeholder ?? AppConstants.Launcher.commandModePlaceholder
        }
        if isAIMode {
            return "Ask, act, or search conversations"
        }
        return themeStore.searchPlaceholder
    }

    @Environment(\.reducesMotion) private var reducesMotion

    var body: some View {
        HStack(spacing: 8) {
            if showsSnowman {
                snowman
            } else {
                ThemeIconView(
                    icon: breadcrumb != nil ? .breadcrumb : (isCommandMode ? .command : (isAIMode ? .ai : .search)),
                    themeStore: themeStore
                )
                .foregroundStyle(
                    themeStore.iconColor(
                        or: isCommandMode || isAIMode || breadcrumb != nil
                            ? themeStore.accentColor() : themeStore.secondaryTextColor())
                )
                .contentTransition(.symbolEffect(.replace))
            }

            if let breadcrumb {
                Text(breadcrumb)
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1)))
                    .foregroundStyle(themeStore.fontColor())
                    .lineLimit(1)
                    .truncationMode(.head)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(themeStore.liftColor(opacity: 0.14), in: Capsule())
                    .accessibilityLabel("Inside \(breadcrumb)")
            }
            SmoothCaretTextField(
                text: $text,
                // Empty: the placeholder is drawn as the overlay below instead,
                // since an NSTextField's own placeholder cannot be animated.
                placeholder: "",
                isFocused: isQueryFocused,
                themeStore: themeStore,
                // Only the assistant composes prose; a search query with a line
                // break in it means nothing to the matcher.
                allowsMultiline: isAIMode,
                onSubmit: onSubmit
            )
            // The field's own placeholder is empty, so it would otherwise
            // reach VoiceOver unnamed. A placeholder configured away
            // still leaves the field a name.
            .accessibilityLabel(placeholderText.isEmpty ? "Search" : placeholderText)
            .frame(maxWidth: .infinity)
            .overlay(alignment: .leading) {
                if text.isEmpty {
                    Text(placeholderText)
                        .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize)))
                        .foregroundStyle(themeStore.placeholderTextColor())
                        .lineLimit(1)
                        .padding(.leading, Layout.placeholderLeadingInset)
                        .allowsHitTesting(false)
                        // Decorative: the field above carries the name.
                        // `allowsHitTesting` does not remove it from the
                        // accessibility tree.
                        .accessibilityHidden(true)
                }
            }

            if showsBetaBadge {
                Text("BETA")
                    .font(
                        themeStore.uiFont(
                            size: CGFloat(max(9, themeStore.settings.fontSize - 4)),
                            weight: .semibold)
                    )
                    .foregroundStyle(themeStore.accentColor().opacity(0.9))
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(themeStore.liftColor(opacity: 0.14), in: Capsule())
                    .accessibilityLabel("AI is in beta")
            }

            if isCommandMode {
                if let command = activeCommand {
                    Text("/\(command.title)")
                        .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .regular))
                        .foregroundStyle(themeStore.fontColor())
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(themeStore.selectionFillColor(), in: Capsule())
                }
                Button("Exit") { onExitCommandMode() }
                    .keyboardShortcut(.escape, modifiers: [.shift])
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .regular))
                    .buttonStyle(.plain)
                    .foregroundStyle(themeStore.secondaryTextColor())
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background {
            if showsBackground {
                RoundedRectangle(cornerRadius: themeStore.barRadius, style: .continuous)
                    .fill(themeStore.controlFillColor())
            }
        }
    }
}

struct CommandFeedbackView: View {
    let message: String
    let themeStore: ThemeStore

    var body: some View {
        Text(message)
            .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize + 4), weight: .semibold))
            .foregroundStyle(themeStore.fontColor())
            .lineLimit(30)
    }
}

struct CommandListView: View {
    let commands: [AppCommand]
    let selectedID: String?
    let activeID: String?
    let themeStore: ThemeStore
    let onSelect: (String) -> Void

    private static let tooltipWidth: CGFloat = 240

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 3) {
                ForEach(commands) { command in
                    HStack(spacing: 6) {
                        ThemeIconView(icon: command.icon, themeStore: themeStore)
                            .frame(width: 18, height: 18)
                            .foregroundStyle(themeStore.iconColor(or: themeStore.accentColor()))
                        VStack(alignment: .leading, spacing: 1) {
                            Text("/\(command.title)")
                                .font(
                                    themeStore.uiFont(
                                        size: CGFloat(themeStore.settings.fontSize - 1), weight: .semibold))
                            Text(command.detail)
                                .font(
                                    themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 2), weight: .regular)
                                )
                                .foregroundStyle(themeStore.secondaryTextColor())
                                .lineLimit(1)
                        }
                        Spacer(minLength: 0)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 5)
                    .background(
                        (selectedID == command.id || activeID == command.id)
                            ? themeStore.selectionFillColor() : Color.clear,
                        in: RoundedRectangle(cornerRadius: themeStore.chipRadius, style: .continuous)
                    )
                    .contentShape(Rectangle())
                    .onTapGesture { onSelect(command.id) }
                    .hoverBubble(width: Self.tooltipWidth, trailing: true) {
                        Text(command.detail)
                            .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 2), weight: .regular))
                            .foregroundStyle(themeStore.fontColor())
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
            .padding(2)
        }
        // Lets the row tooltip extend past the sidebar.
        .scrollClipDisabled()
        .padding(5)
        // No outer panel-fill: matches the bg-less right column. Rows
        // sit directly on the command-mode backdrop. Only the selected /
        // active row paints a backdrop (selectionFillColor); other rows
        // are transparent.
        .frame(maxHeight: .infinity, alignment: .top)
    }
}

struct CommandInputBar: View {
    @Binding var text: String
    let command: AppCommand
    let isQueryFocused: FocusState<Bool>.Binding
    let themeStore: ThemeStore
    let onSubmit: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            ThemeIconView(icon: command.icon, themeStore: themeStore)
                .foregroundStyle(themeStore.iconColor(or: themeStore.accentColor()))

            SmoothCaretTextField(
                text: $text,
                placeholder: command.placeholder,
                isFocused: isQueryFocused,
                themeStore: themeStore,
                focusesOnAppear: true,
                onSubmit: onSubmit
            )
            .frame(maxWidth: .infinity)

            Text("/\(command.id)")
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .regular))
                .foregroundStyle(themeStore.fontColor())
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(themeStore.selectionFillColor(), in: Capsule())
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .background(
            themeStore.controlFillColor(), in: RoundedRectangle(cornerRadius: themeStore.barRadius, style: .continuous))
    }
}

struct CommandHeaderBar: View {
    let command: AppCommand
    let themeStore: ThemeStore
    let subtitle: String

    var body: some View {
        HStack(spacing: 8) {
            ThemeIconView(icon: command.icon, themeStore: themeStore)
                .foregroundStyle(themeStore.iconColor(or: themeStore.accentColor()))

            Text(subtitle)
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize), weight: .regular))
                .foregroundStyle(themeStore.secondaryTextColor())

            Spacer(minLength: 0)

            Text("/\(command.id)")
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .regular))
                .foregroundStyle(themeStore.fontColor())
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(themeStore.selectionFillColor(), in: Capsule())
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .background(
            themeStore.controlFillColor(), in: RoundedRectangle(cornerRadius: themeStore.barRadius, style: .continuous))
    }
}

struct ResultsListView: View {
    typealias RowDigits = AppConstants.Launcher.ResultRowDigits

    let results: [LauncherResult]
    let selectedID: String?
    let pickedKeys: Set<String>
    let themeStore: ThemeStore
    /// The top row in view, which ⌃1 opens. Reported as the list scrolls.
    @Binding var firstRowInView: String?
    /// See `LauncherRowView.liveDetail`; shown on the selected row only.
    var selectedRowDetail: String? = nil
    let onSelect: (String) -> Void
    let onOpen: (String) -> Void

    /// Backs the single selection pill that glides between rows.
    @Namespace private var selectionNamespace

    var body: some View {
        let firstInView = RowDigits.firstInView(results, id: firstRowInView)
        ScrollViewReader { proxy in
            ScrollView(.vertical, showsIndicators: false) {
                LazyVStack(spacing: 4) {
                    ForEach(Array(results.enumerated()), id: \.element.id) { index, result in
                        LauncherRowView(
                            result: result,
                            isSelected: selectedID == result.id,
                            isPicked: pickedKeys.contains("\(result.kind.rawValue)|\(result.path)"),
                            isLast: result.id == results.last?.id,
                            selectionNamespace: selectionNamespace,
                            liveDetail: selectedID == result.id ? selectedRowDetail : nil,
                            digit: RowDigits.digit(forRow: index, firstInView: firstInView),
                            onOpen: {
                                onSelect(result.id)
                                onOpen(result.id)
                            }
                        )
                        .equatable()
                        .id(result.id)
                    }
                }
                .scrollTargetLayout()
                .padding(2)
            }
            .onScrollTargetVisibilityChange(idType: String.self, threshold: RowDigits.visibleThreshold) { ids in
                let inView = Set(ids)
                firstRowInView = results.first { inView.contains($0.id) }?.id
            }
            // A list shown again starts at its top, not where the last one was.
            .onDisappear { firstRowInView = nil }
            .onChange(of: selectedID) { _, newID in
                guard let newID else { return }
                // No anchor, so this scrolls the minimum needed to bring the row
                // into view and does nothing at all while the selection is
                // already visible. `.center` re-centred on every keypress, which
                // slid the whole list under a stationary pill and made the one
                // thing that actually moved the hardest thing to follow.
                //
                // Same curve as the pill, so the two stay together on the scrolls
                // that do happen.
                withAnimation(Motion.Selection.glide) {
                    proxy.scrollTo(newID)
                }
            }
        }
    }
}

/// The picks as pills over the results, each with its (x), then Open all
/// and Clear; the preview column stays with the selection.
struct PickedPillsBar: View {
    let pickedKeys: [String]
    let pickedByKey: [String: LauncherResult]
    let themeStore: ThemeStore
    let onRemove: (String) -> Void
    let onClearAll: () -> Void
    let onOpenAll: () -> Void

    private enum Layout {
        static let barSpacing: CGFloat = 8
        static let barPaddingX: CGFloat = 8
        static let barPaddingBottom: CGFloat = 4
        static let pillSpacing: CGFloat = 6
        static let pillIcon: CGFloat = 14
        static let pillTitleMaxWidth: CGFloat = 180
        static let chordPaddingX: CGFloat = 5
        static let chordPaddingY: CGFloat = 1
        static let fontSizeDrop: Double = 2
        static let minFontSize: Double = 10
    }

    private var font: Font {
        let size = max(Layout.minFontSize, themeStore.settings.fontSize - Layout.fontSizeDrop)
        return themeStore.uiFont(size: CGFloat(size), weight: .regular)
    }

    var body: some View {
        HStack(spacing: Layout.barSpacing) {
            ScrollViewReader { proxy in
                ScrollView(.horizontal) {
                    HStack(spacing: Layout.pillSpacing) {
                        ForEach(pickedKeys, id: \.self) { key in
                            if let result = pickedByKey[key] {
                                pill(result, key: key).id(key)
                            }
                        }
                    }
                }
                .scrollIndicators(.hidden)
                .onChange(of: pickedKeys.last) { _, last in
                    guard let last else { return }
                    withAnimation(Motion.Insert.animation) {
                        proxy.scrollTo(last, anchor: .trailing)
                    }
                }
            }
            Button(action: onOpenAll) {
                HStack(spacing: Layout.pillSpacing) {
                    Text("Open all (\(pickedKeys.count))")
                    Text("⇧↵")
                        .padding(.horizontal, Layout.chordPaddingX)
                        .padding(.vertical, Layout.chordPaddingY)
                        .background(
                            themeStore.controlFillColor(),
                            in: RoundedRectangle(cornerRadius: themeStore.microRadius, style: .continuous)
                        )
                        .foregroundStyle(themeStore.mutedTextColor())
                }
                .font(font)
            }
            .buttonStyle(.borderless)
            .foregroundStyle(themeStore.accentColor())
            .fixedSize()
            Button(action: onClearAll) {
                Text("Clear").font(font)
            }
            .buttonStyle(.borderless)
            .foregroundStyle(themeStore.secondaryTextColor())
            .fixedSize()
        }
        .padding(.horizontal, Layout.barPaddingX)
        .padding(.bottom, Layout.barPaddingBottom)
    }

    private func pill(_ result: LauncherResult, key: String) -> some View {
        RemovablePill(themeStore: themeStore, removeLabel: "Remove \(result.title)") {
            onRemove(key)
        } label: {
            Image(nsImage: themeStore.fileIcon(forPath: result.path))
                .resizable()
                .scaledToFit()
                .foregroundStyle(themeStore.iconColor(or: .primary))
                .frame(width: Layout.pillIcon, height: Layout.pillIcon)
            Text(result.title)
                .lineLimit(1)
                .truncationMode(.middle)
                .frame(maxWidth: Layout.pillTitleMaxWidth, alignment: .leading)
        }
        .help(result.path)
    }
}

struct HintBar: View {
    /// Today's done/total quick view, clickable to open /todo. Shown on
    /// the home screen in place of the command-mode hint.
    struct TodoQuickView {
        let done: Int
        let total: Int
        /// Names of today's unfinished tasks, listed in the hover tooltip.
        let openTasks: [String]
        let onTap: () -> Void
    }

    let hint: String
    var todo: TodoQuickView? = nil
    let themeStore: ThemeStore

    private enum Layout {
        /// How far the hint may shrink before it truncates instead. Enough to
        /// absorb a long hint or a large font setting, not so much that the bar
        /// becomes unreadable.
        static let minimumScale: CGFloat = 0.75
    }

    private var hintFont: Font {
        themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .regular)
    }

    var body: some View {
        // One line, always. The hint is a reminder, not content: a second line
        // would reflow the whole bar as the selection changes, and a longer
        // font or another hint must shrink the text rather than move the layout.
        HStack(spacing: 0) {
            Text(hint)
                .font(hintFont)
                .foregroundStyle(themeStore.hintTextColor())
                .lineLimit(1)
                .minimumScaleFactor(Layout.minimumScale)
                .truncationMode(.tail)
                .layoutPriority(1)

            if let todo {
                if !hint.isEmpty {
                    Text("  •  ")
                        .font(hintFont)
                        .foregroundStyle(themeStore.hintTextColor())
                        .lineLimit(1)
                        .fixedSize()
                }
                Button(action: todo.onTap) {
                    HStack(spacing: 5) {
                        Image(systemName: "checklist")
                            .font(.system(size: CGFloat(themeStore.settings.fontSize - 3)))
                        Text("Todo \(todo.done)/\(todo.total)")
                            .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .semibold))
                            .lineLimit(1)
                            .fixedSize()
                    }
                    .foregroundStyle(themeStore.accentColor())
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                // hoverBubble (not hoverTooltip): the popover would
                // swallow the first click; the bubble is click-through,
                // so tapping always opens /todo directly.
                .hoverBubble(isEnabled: !todo.openTasks.isEmpty, width: 240) {
                    openTasksBubbleContent(todo)
                }
            }
        }
    }

    private func openTasksBubbleContent(_ todo: TodoQuickView) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Unfinished today")
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 3), weight: .semibold))
                .foregroundStyle(themeStore.mutedTextColor())
            ForEach(Array(todo.openTasks.enumerated()), id: \.offset) { _, name in
                Text("• \(name)")
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 2)))
                    .foregroundStyle(themeStore.fontColor())
                    .lineLimit(2)
            }
        }
    }
}

/// The two histories share the empty screen's layout and differ only in
/// wording, so the words travel as a value rather than a second copy of it.
struct ClipboardEmptyStateCopy {
    let symbol: String
    let title: String
    let headline: String
    let detail: String
    let tips: String

    static let deletionFailed = ClipboardEmptyStateCopy(
        symbol: "exclamationmark.triangle",
        title: "Clipboard History",
        headline: "Couldn’t clear saved history",
        detail: "Recording is paused. Saved clips may still be on disk.",
        tips: "Reload the config or restart Look to retry deletion. Recording can resume only after cleanup succeeds."
    )

    static let disabled = ClipboardEmptyStateCopy(
        symbol: "doc.on.clipboard",
        title: "Clipboard History",
        headline: "Clipboard history is off",
        detail: "Look isn’t recording copied text or images.",
        tips: "Set clipboard_history_enabled=true in your config and reload it to record new copies."
    )

    static let text = ClipboardEmptyStateCopy(
        symbol: "doc.on.clipboard",
        title: "Clipboard History",
        headline: "No clipboard items yet",
        detail: "Copy any text, then search with c\"word to find it here.",
        tips:
            "• Type c\" to list latest 10 clips\n• Type c\"mail to filter\n• Press Enter to copy selected item"
    )

    static let images = ClipboardEmptyStateCopy(
        symbol: "photo.on.rectangle",
        title: "Copied Images",
        headline: "No images copied yet",
        detail: "Copy a picture or an image file, then find it here with ci\"name.",
        tips:
            "• Type ci\" to list the latest images\n• Type ci\"logo to filter by name\n• Press Enter to copy the selected image"
    )
}

struct ClipboardEmptyStateView: View {
    let themeStore: ThemeStore
    var copy: ClipboardEmptyStateCopy = .text
    /// Info above help instead of beside it, for the single-column compact layout.
    var stacked = false

    var body: some View {
        let stack = stacked ? AnyLayout(VStackLayout(spacing: 0)) : AnyLayout(HStackLayout(spacing: 0))
        stack {
            ClipboardEmptyInfoView(themeStore: themeStore, copy: copy)
                .fixedSize(horizontal: false, vertical: stacked)

            Rectangle()
                .fill(themeStore.dividerColor())
                .frame(width: stacked ? nil : 1, height: stacked ? 1 : nil)
                .padding(stacked ? .horizontal : .vertical, 4)

            ClipboardEmptyHelpView(themeStore: themeStore, copy: copy)
        }
    }
}

/// Left half of the clipboard empty state - split out so the launcher can render
/// it as its own card (matching the results list) when the panes are floating.
struct ClipboardEmptyInfoView: View {
    let themeStore: ThemeStore
    var copy: ClipboardEmptyStateCopy = .text

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: copy.symbol)
                    .foregroundStyle(themeStore.accentColor())
                Text(copy.title)
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize + 1), weight: .semibold))
            }

            Text(copy.headline)
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize), weight: .medium))
                .foregroundStyle(themeStore.secondaryTextColor())

            Text(copy.detail)
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .regular))
                .foregroundStyle(themeStore.secondaryTextColor())
                .lineLimit(2)

            Spacer(minLength: 0)
        }
        .padding(12)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

/// Right half of the clipboard empty state (the "How to use" tips).
struct ClipboardEmptyHelpView: View {
    let themeStore: ThemeStore
    var copy: ClipboardEmptyStateCopy = .text

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("How to use")
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize), weight: .semibold))
                .foregroundStyle(themeStore.fontColor())
            Text(copy.tips)
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .regular))
                .foregroundStyle(themeStore.secondaryTextColor())
                .lineSpacing(4)
            Spacer(minLength: 0)
        }
        .padding(12)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

struct RecentEmptyStateView: View {
    let themeStore: ThemeStore

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: "clock.arrow.circlepath")
                    .foregroundStyle(themeStore.accentColor())
                Text("Recent files & folders")
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize + 1), weight: .semibold))
            }

            Text("Nothing recent yet")
                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize), weight: .medium))
                .foregroundStyle(themeStore.secondaryTextColor())

            Text(
                "Open files/folders through Look, or download/create some - newest activity shows here. Type rc\"word to filter."
            )
            .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .regular))
            .foregroundStyle(themeStore.secondaryTextColor())
            .lineLimit(3)

            Spacer(minLength: 0)
        }
        .padding(12)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

struct LauncherHelpScreenView: View {
    private enum Metrics {
        /// Wider than the gap between capsules, so the group reads as one unit
        /// next to the title rather than a sixth capsule.
        static let titleRowSpacing: CGFloat = 12
    }

    let themeStore: ThemeStore
    /// Where the screen opens. ⌘H from AI mode passes `.ai` so the assistant's
    /// keys are the first thing on screen.
    var initialTopic: ShortcutTopicFilter = .all

    @State private var topic: ShortcutTopicFilter

    init(themeStore: ThemeStore, initialTopic: ShortcutTopicFilter = .all) {
        self.themeStore = themeStore
        self.initialTopic = initialTopic
        _topic = State(initialValue: initialTopic)
    }

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: 14) {
                // The topics ride in the title row rather than owning a band of
                // their own: they are navigation for this screen, and a full
                // row of them pushed the first shortcut below the fold.
                HStack(spacing: Metrics.titleRowSpacing) {
                    Text(LauncherHelpContent.title)
                        .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize + 3), weight: .semibold))
                        .fixedSize()
                    topicPicker
                    Spacer(minLength: 0)
                    Text(LauncherHelpContent.closeHint)
                        .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .regular))
                        .foregroundStyle(themeStore.mutedTextColor())
                        .fixedSize()
                }

                AppUpdateStatusView(themeStore: themeStore)

                Text(LauncherHelpContent.subtitle)
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize), weight: .regular))
                    .foregroundStyle(themeStore.secondaryTextColor())

                ForEach(topic.groups) { group in
                    ShortcutGroupView(title: group.title, entries: group.entries)
                }
            }
            .padding(12)
        }
        // The screen is rebuilt on each open, but a reused instance would keep
        // the last topic and ignore where the reader came from.
        .onChange(of: initialTopic) { _, requested in topic = requested }
    }

    private var topicPicker: some View {
        ShortcutTopicPicker(themeStore: themeStore, topic: $topic)
    }
}

private enum LauncherHelpContent {
    static let title = "Help"
    static let closeHint = "Cmd+H to close"
    static let subtitle = "Quick guide for app list, clipboard search, and command flow."
}
