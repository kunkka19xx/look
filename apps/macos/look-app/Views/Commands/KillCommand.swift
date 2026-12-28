import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct KillCommand {
    /// Row cap for the fuzzy query path (mirrors linows `KILL_RESULT_LIMIT`).
    private static let resultLimit = 60

    struct Candidate: Identifiable {
        let id: String
        let displayName: String
        let pid: Int32
        let icon: NSImage?
        let number: Int
        let detail: String
    }

    private static func getRunningApps() -> [NSRunningApplication] {
        NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular }
            .sorted { ($0.localizedName ?? "") < ($1.localizedName ?? "") }
    }

    private static func appCandidates(
        from apps: [NSRunningApplication], ports: [Int32: [Int]]
    ) -> [Candidate] {
        apps.enumerated().map { index, app in
            Candidate(
                id: "app-\(app.processIdentifier)-\(index)",
                displayName: app.localizedName ?? "Unknown",
                pid: app.processIdentifier,
                icon: app.icon,
                number: index + 1,
                detail: detail(pid: app.processIdentifier, ports: ports)
            )
        }
    }

    /// App rows carry no ports of their own, so both paths read the snapshot.
    private static func detail(pid: Int32, ports: [Int32: [Int]]) -> String {
        LauncherProcessFeature.pidLabel(pid: pid, ports: ports[pid] ?? [])
    }

    /// Strips the optional `:` / `port ` port-search affordance so `:3000` and
    /// `3000` resolve identically through the one numeric path (exact port >
    /// partial > PID) rather than a separate lsof lookup.
    private static func normalize(_ searchTerm: String) -> String {
        let trimmed = searchTerm.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.hasPrefix(":") {
            return String(trimmed.dropFirst()).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        if trimmed.lowercased().hasPrefix("port ") {
            return String(trimmed.dropFirst(5)).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        return trimmed
    }

    /// `processes` is the cached `ProcessFinderModel` snapshot: this runs in a
    /// SwiftUI body, so it must never walk the process table itself.
    static func suggestions(searchTerm: String, processes: [ProcessScoring.Candidate]) -> [Candidate] {
        let term = normalize(searchTerm)
        let apps = getRunningApps()
        // Built once per call: this runs in a SwiftUI body, so a per-row scan
        // of the snapshot would repeat for every candidate.
        let ports = Dictionary(
            processes.lazy.filter { !$0.ports.isEmpty }.map { ($0.pid, $0.ports) },
            uniquingKeysWith: { first, _ in first })

        // Empty query lists apps only (the panel's default view).
        if term.isEmpty {
            return appCandidates(from: apps, ports: ports)
        }

        // Non-empty query: fuzzy over apps + processes, apps first, deduped by
        // PID (ProcessScoring mirrors the Rust `rank_kill_targets`; the fuzzy
        // score is the same `core/matching` scorer over FFI).
        let appPairs = apps.map { (name: $0.localizedName ?? "Unknown", pid: $0.processIdentifier) }
        let lowered = term.lowercased()
        let ranked = ProcessScoring.rankKillTargets(
            apps: appPairs, procs: processes, query: term
        ) { title in
            EngineBridge.shared.fuzzyScore(query: lowered, title: title)
        }

        return ranked.prefix(resultLimit).enumerated().map { index, target in
            Candidate(
                id: "\(target.isApp ? "app" : "proc")-\(target.pid)-\(index)",
                displayName: target.name,
                pid: target.pid,
                icon: LauncherProcessFeature.icon(forPID: target.pid),
                number: index + 1,
                detail: detail(pid: target.pid, ports: ports)
            )
        }
    }

    /// SIGKILL a process, routed through the native `ProcessService.kill`.
    static func kill(pid: Int32, name: String, completion: (_ message: String, _ killed: Bool) -> Void) {
        switch ProcessService.kill(pid: pid) {
        case .success:
            completion("Killed: \(name) (PID: \(pid))", true)
        case .failure(let error):
            completion("Failed to kill \(name): \(error.message)", false)
        }
    }
}

struct KillCommandView: View {
    let suggestions: [KillCommand.Candidate]
    let selectedIndex: Int?
    let emptyMessage: String
    let themeStore: ThemeStore

    let onSelect: (KillCommand.Candidate) -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(suggestions.prefix(20), id: \.id) { candidate in
                    Button {
                        onSelect(candidate)
                    } label: {
                        HStack(spacing: 10) {
                            Image(nsImage: candidate.icon ?? NSWorkspace.shared.icon(for: .application))
                                .resizable()
                                .frame(width: 20, height: 20)
                            Text(candidate.displayName)
                                .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize), weight: .medium))
                                .foregroundStyle(themeStore.fontColor())
                            Spacer()
                            Text(candidate.detail)
                                .font(
                                    themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 2), weight: .regular)
                                )
                                .foregroundStyle(themeStore.mutedTextColor())
                            if selectedIndex == candidate.number {
                                Text("→ Enter")
                                    .font(
                                        themeStore.uiFont(
                                            size: CGFloat(themeStore.settings.fontSize - 2), weight: .regular)
                                    )
                                    .foregroundStyle(themeStore.accentColor())
                            }
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(
                            selectedIndex == candidate.number
                                ? themeStore.selectionFillColor() : .clear,
                            in: RoundedRectangle(cornerRadius: themeStore.chipRadius, style: .continuous)
                        )
                    }
                    .buttonStyle(.plain)
                }

                if suggestions.isEmpty {
                    Text(emptyMessage)
                        .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .regular))
                        .foregroundStyle(themeStore.mutedTextColor())
                        .padding(.horizontal, 10)
                        .padding(.vertical, 8)
                }
            }
            .padding(2)
        }
    }
}

struct KillConfirmationBar: View {
    let candidate: KillCommand.Candidate
    let themeStore: ThemeStore
    let onConfirm: () -> Void
    let onCancel: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            Image(nsImage: candidate.icon ?? NSWorkspace.shared.icon(for: .application))
                .resizable()
                .frame(width: 24, height: 24)
            VStack(alignment: .leading, spacing: 2) {
                Text("Kill \(candidate.displayName)?")
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize), weight: .semibold))
                    .foregroundStyle(themeStore.fontColor())
                Text(candidate.detail)
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 2), weight: .regular))
                    .foregroundStyle(themeStore.mutedTextColor())
            }
            Spacer()
            Button {
                onConfirm()
            } label: {
                Text("Y / Yes")
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .medium))
                    .foregroundStyle(themeStore.onDangerColor())
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(themeStore.dangerColor(), in: Capsule())
            }
            .buttonStyle(.plain)
            Button {
                onCancel()
            } label: {
                Text("N / No")
                    .font(themeStore.uiFont(size: CGFloat(themeStore.settings.fontSize - 1), weight: .medium))
                    .foregroundStyle(themeStore.fontColor())
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(themeStore.controlFillColor(), in: Capsule())
            }
            .buttonStyle(.plain)
        }
        .padding(10)
        .background(
            themeStore.controlFillColor().opacity(0.92),
            in: RoundedRectangle(cornerRadius: themeStore.barRadius, style: .continuous))
    }
}
