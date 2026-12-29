import AppKit
import SwiftUI

/// In-process text-file preview: reads the first chunk of a text/code
/// file off the main thread, syntax-highlights it, and displays it in
/// an AppKit NSTextView (much faster than SwiftUI Text for large
/// attributed strings).
///
/// The file is already size-capped upstream (see
/// `QuickLookPreviewService.sizeCap`); this view additionally caps the
/// displayed content at 16 KB.
struct TextFilePreview: View {
    @EnvironmentObject private var themeStore: ThemeStore
    let path: String
    let maxHeight: CGFloat

    // NSAttributedString isn't Sendable but is documented thread-safe
    // for read access; mark the static empty constant nonisolated(unsafe).
    nonisolated(unsafe) private static let empty = NSAttributedString(string: "")

    nonisolated private final class HighlightResult: @unchecked Sendable {
        let attr: NSAttributedString
        let key: String?
        init(_ attr: NSAttributedString, _ key: String?) {
            self.attr = attr
            self.key = key
        }
    }

    private struct Shown: Hashable {
        let path: String
        let syntax: ResolvedTheme.Syntax
    }

    @State private var content: NSAttributedString = TextFilePreview.empty
    @State private var contentPath: String?

    private var displayFont: NSFont {
        themeStore.monoNSFont(size: CGFloat(themeStore.settings.fontSize - 2))
    }

    var body: some View {
        HighlightedTextView(
            attributed: content,
            font: displayFont,
            defaultColor: NSColor(themeStore.secondaryTextColor())
        )
        .frame(maxWidth: .infinity, maxHeight: maxHeight)
        .background(
            themeStore.controlFillColor(),
            in: RoundedRectangle(cornerRadius: themeStore.controlRadius, style: .continuous)
        )
        .task(id: Shown(path: path, syntax: themeStore.activeTheme.syntax)) {
            let p = path
            let syntax = themeStore.activeTheme.syntax
            // Cache hit → paint immediately, no debounce / no I/O.
            if let attrs = try? FileManager.default.attributesOfItem(atPath: p),
                let mtime = attrs[.modificationDate] as? Date,
                let size = attrs[.size] as? Int64,
                let cached = HighlightedTextCache.get(
                    HighlightedTextCache.key(path: p, mtime: mtime, size: size, syntax: syntax)
                )
            {
                content = cached
                contentPath = p
                return
            }

            // A recolor keeps the old text up, so the reader's place survives.
            if contentPath != p { content = Self.empty }
            try? await Task.sleep(nanoseconds: 150_000_000)
            if Task.isCancelled { return }

            let result = await Task.detached { () -> HighlightResult in
                guard let text = QuickLookPreviewService.head(ofFile: p) else {
                    return HighlightResult(Self.empty, nil)
                }
                let highlighted = SyntaxHighlighter.highlight(text, path: p, colors: syntax)
                let attrs = try? FileManager.default.attributesOfItem(atPath: p)
                let mtime = attrs?[.modificationDate] as? Date
                let size = attrs?[.size] as? Int64
                let keyStr: String? =
                    (mtime != nil && size != nil)
                    ? HighlightedTextCache.key(path: p, mtime: mtime!, size: size!, syntax: syntax)
                    : nil
                return HighlightResult(highlighted, keyStr)
            }.value
            if Task.isCancelled { return }
            content = result.attr
            contentPath = p
            if let keyStr = result.key {
                HighlightedTextCache.set(keyStr, result.attr)
            }
        }
    }
}
