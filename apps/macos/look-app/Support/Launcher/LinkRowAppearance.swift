import Foundation

/// The symbol for a row whose action is "open this URL". Derived from the
/// scheme rather than stored on the row: the id already carries the URL, and a
/// second copy of "what kind of link is this" is a second thing to keep true.
nonisolated enum LinkRowAppearance {
    static func icon(forURL url: String) -> ThemeIcon {
        let lower = url.lowercased()
        if lower.hasPrefix("sms:") || lower.hasPrefix("imessage:") { return .chat }
        if lower.hasPrefix("tel:") { return .phone }
        // FaceTime audio and video, and every conferencing link.
        return .video
    }
}
