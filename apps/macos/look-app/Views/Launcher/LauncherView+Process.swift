import AppKit
import SwiftUI

/// `ps"` process-finder mode: fuzzy-matches running processes and drives the
/// per-selection preview, on-demand CPU (Enter), kill (Cmd+D), and copy-PID
/// (Cmd+C). Keys follow macOS conventions (Cmd, not Ctrl).
extension LauncherView {
    var isProcessQuery: Bool { LauncherProcessFeature.isProcessQuery(query) }

    /// Scored process rows. Empty query → alphabetical listing; otherwise ranked
    /// by `ProcessScoring` (numeric port/PID tiers above fuzzy name matches),
    /// capped at the result limit. Scored against the cached snapshot.
    var processResults: [LauncherResult] {
        guard let term = LauncherProcessFeature.searchTerm(from: query) else { return [] }
        let lowered = term.lowercased()
        let ranked = processModel.ranked(term: term) { title in
            bridge.fuzzyScore(query: lowered, title: title)
        }
        return ranked.prefix(AppConstants.Launcher.Process.resultLimit).map(LauncherProcessFeature.makeResult)
    }

    /// The pid of the currently selected process row, or nil when the selection
    /// isn't a process.
    var selectedProcessPID: Int32? {
        guard isProcessQuery, let selectedResultID else { return nil }
        return LauncherProcessFeature.pid(fromResultID: selectedResultID)
    }

    func loadProcessDetailForSelection() {
        guard let pid = selectedProcessPID else { return }
        processModel.loadDetail(pid: pid)
    }

    func processDetail(for result: LauncherResult) -> ProcessDetail? {
        guard let pid = result.processPID else { return nil }
        return processModel.details[pid]
    }

    func processCPU(for result: LauncherResult) -> Double? {
        guard let pid = result.processPID else { return nil }
        return processModel.cpu[pid]
    }

    /// Compact has no preview, so the selected process row carries its memory
    /// and, once measured, its CPU.
    var compactProcessDetail: String? {
        guard isCompactLayout,
            let result = displayedResults.first(where: { $0.id == selectedResultID }),
            result.kind == .process
        else { return nil }
        var parts: [String] = []
        if let detail = processDetail(for: result) {
            parts.append(ByteCountFormatter.string(fromByteCount: Int64(detail.memoryKB) * 1024, countStyle: .file))
        }
        if let cpu = processCPU(for: result) {
            parts.append(String(format: "%.1f%% CPU", cpu))
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    func isMeasuringCPU(for result: LauncherResult) -> Bool {
        guard let pid = result.processPID else { return false }
        return processModel.measuringCPU.contains(pid)
    }

    /// Enter measures the selected process's CPU% on demand (see `ProcessService.cpu`).
    func measureCPUForSelectedProcess() {
        guard let pid = selectedProcessPID else { return }
        processModel.measureCPU(pid: pid)
    }

    func askToKillSelectedProcess() {
        guard let selected = displayedResults.first(where: { $0.id == selectedResultID }),
            let pid = selected.processPID
        else { return }
        askToKill(
            pid: pid,
            name: selected.title,
            icon: LauncherProcessFeature.icon(forPID: pid),
            detail: LauncherProcessFeature.pidLabel(pid: pid, ports: selected.processPorts ?? []),
            kill: { killProcess(pid: pid, name: selected.title) }
        )
    }

    /// Refuses when another process took the pid while the question was up.
    /// Best effort: the pid can still change hands between check and signal.
    func askToKill(pid: Int32, name: String, icon: NSImage, detail: String, kill: @escaping () -> Void) {
        let startedAt = ProcessService.startedAt(pid: pid)
        pendingConfirm = ConfirmRequest(icon: icon, title: "Kill \(name)?", detail: detail) {
            guard ProcessService.startedAt(pid: pid) == startedAt else {
                processModel.refreshSnapshot()
                showBanner("\(name) already quit")
                return
            }
            kill()
        }
    }

    /// SIGKILL, surfacing a clear error on failure (protected / another user's
    /// process) rather than a silent no-op.
    private func killProcess(pid: Int32, name: String) {
        switch processModel.kill(pid: pid) {
        case .success:
            showBanner("Killed \(name) (PID \(pid))", style: .success)
        case .failure(let error):
            showBanner("Could not kill \(name): \(error.message)", style: .error)
        }
    }

    /// Move the selection off a row the latest snapshot dropped (killed or
    /// exited). Driven by `candidates`, so it runs when the refresh lands.
    func repairProcessSelection() {
        guard isProcessQuery, selectedResultID != nil else { return }
        if !displayedResults.contains(where: { $0.id == selectedResultID }) {
            selectedResultID = displayedResults.first?.id
        }
    }

    /// Cmd+C copies the selected process's PID.
    func copySelectedProcessPID() {
        guard let pid = selectedProcessPID else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(String(pid), forType: .string)
        showBanner("Copied PID \(pid)", style: .success)
    }
}
