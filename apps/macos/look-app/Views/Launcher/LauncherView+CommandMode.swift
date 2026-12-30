import AppKit
import SwiftUI
import UniformTypeIdentifiers

extension LauncherView {
    func scheduleKillListRefresh() {
        // Drop the killed process from the shared snapshot; the ticks re-read it.
        processModel.refreshSnapshot()
        killListRefreshTick &+= 1
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) {
            killListRefreshTick &+= 1
            if activeCommandID == AppConstants.Launcher.Command.kill {
                selectedKillSuggestionIndex = killSuggestions.first?.number
            }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) {
            killListRefreshTick &+= 1
            if activeCommandID == AppConstants.Launcher.Command.kill {
                selectedKillSuggestionIndex = killSuggestions.first?.number
            }
        }
    }

    func requestCommandInputFocusIfNeeded() {
        guard isCommandMode else { return }
        guard activeCommandAcceptsInput else {
            isQueryFocused = false
            return
        }
        DispatchQueue.main.async {
            guard isCommandMode, activeCommandAcceptsInput else { return }
            focusActiveInput(recoveryDelays: [0.0], activateApp: false)
        }
    }

    func enterCommandMode() {
        // Reopen the last-visited command panel; fall back to /calc on
        // first run (or if the persisted id refers to a command no
        // longer in the catalog).
        let preferred = appUIState.lastCommandID ?? AppConstants.Launcher.Command.calc
        let resolved =
            commandCatalog.contains { $0.id == preferred }
            ? preferred
            : AppConstants.Launcher.Command.calc
        enterCommandMode(commandID: resolved, prefilledInput: "")
    }

    func enterCommandMode(commandID: String, prefilledInput: String) {
        showsHelpScreen = false
        query = ""
        isCommandMode = true
        commandFeedback = ""
        activeCommandID = commandID
        selectedCommandID = commandID
        commandInput = prefilledInput
        focusActiveInput(recoveryDelays: [0.0, 0.04], activateApp: false)
    }

    // Detects `:cmdid<space>...` (live trigger) and bare `:cmdid` (submit-only
    // trigger). Returns nil if `input` doesn't begin with `:` or the id after
    // `:` (up to the first whitespace) isn't an exact match for a command in
    // the catalog. `hasSpace` distinguishes the two trigger paths.
    func extractInlineCommand(from input: String) -> (id: String, args: String, hasSpace: Bool)? {
        guard input.hasPrefix(":") else { return nil }
        let body = input.dropFirst()

        if let spaceIdx = body.firstIndex(where: { $0.isWhitespace }) {
            let id = String(body[..<spaceIdx]).lowercased()
            guard !id.isEmpty, commandCatalog.contains(where: { $0.id == id }) else { return nil }
            let args = String(body[body.index(after: spaceIdx)...])
            return (id, args, true)
        }

        let id = String(body).lowercased()
        guard !id.isEmpty, commandCatalog.contains(where: { $0.id == id }) else { return nil }
        return (id, "", false)
    }

    func exitCommandMode() {
        guard isCommandMode else { return }
        isCommandMode = false
        commandInput = ""
        commandFeedback = ""
        activeCommandID = nil
        selectedCommandID = nil
        refreshSearchResults()
        focusActiveInput(recoveryDelays: [0.0, 0.04], activateApp: false)
    }

    /// Whether Enter should escalate over the current selection: yes when
    /// nothing is selected or the selection is just the auto-seeded web-search
    /// suggestion row; a URL, calc, prefix, or real result row keeps Enter.
    private var escalationBeatsSelection: Bool {
        guard let selectedResultID,
            let selected = displayedResults.first(where: { $0.id == selectedResultID })
        else { return true }
        if case .webSuggestion = SyntheticRow.classify(resultID: selected.id) {
            return true
        }
        return false
    }

    /// Dead-end Enter in the main bar: hand the phrasing to the AI surface so
    /// the routing ladder (actions, recall, chat) reads it, with its confirm
    /// gates. Mirrors the `>` entry path, then submits immediately.
    func escalateToAIMode(with text: String) {
        isAIMode = true
        conversationCache = ConversationStore.load()
        recordAIPrompt(text)
        actionController.attachments = attachments
        actionController.submitExplicitAIQuery(text)
        clearQuerySilently()
        clearAttachments()
        // The whole panel below the bar swaps (results list -> AI session), so
        // a single `isQueryFocused = true` can land before the layout settles.
        // focusActiveInput retries and also sets first responder in AppKit.
        focusActiveInput(activateApp: false)
    }

    /// Clears the input without triggering the AI side effects of the query
    /// `onChange` (clearFeedback / handleComposeCleared): a submit's just-set
    /// state - feedback, confirm bar, running plan/chat - must survive its own
    /// clear.
    func clearQuerySilently() {
        // Only arm the flag when the assignment will actually fire `onChange`.
        // An already-empty query publishes nothing, and a stale flag would then
        // swallow the AI side effects of the user's NEXT keystroke.
        guard !query.isEmpty else { return }
        querySilentlyCleared = true
        query = ""
    }

    func handleSubmit() {
        logUIEvent(
            "submit isCommand=\(isCommandMode) active=\(activeCommandID ?? "nil") selectedKill=\(selectedKillSuggestionIndex.map(String.init) ?? "nil") pendingKill=\(pendingConfirm?.title ?? "nil") input='\(commandArgsPart)'"
        )

        // A highlighted `@`-mention takes Enter as "attach this file". With
        // nothing highlighted this returns false and Enter sends, so the popup
        // never swallows a message the user meant to send.
        if acceptHighlightedMention() { return }

        // A pending action bar takes Enter as "confirm". Stay in AI mode with a
        // cleared input, ready for the next message; Esc leaves.
        if actionController.isPresenting {
            actionController.confirm()
            clearQuerySilently()
            DispatchQueue.main.async { isQueryFocused = true }
            return
        }

        // AI mode: a bare number answers a disambiguation first, then continues
        // a listed conversation; anything else is a message (deterministic `@`
        // first, then planner/chat).
        let submitTrimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        if !isCommandMode, isAIMode {
            // The picker takes Enter: a bare Enter joins the highlighted
            // row, a typed number picks that one. Before the message path, so
            // "1" answers the list rather than becoming a new question.
            if actionController.linkPicker != nil {
                if submitTrimmed.isEmpty {
                    openHighlightedLink()
                    DispatchQueue.main.async { isQueryFocused = true }
                    return
                }
                if let number = Int(submitTrimmed), actionController.selectPickerRow(number: number) {
                    openHighlightedLink()
                    DispatchQueue.main.async { isQueryFocused = true }
                    return
                }
                // Anything else typed is a new request, so the list stops being
                // the answer and the message path below takes over.
                actionController.clearPicker()
            }
            if let choice = actionController.pendingChoice,
                let number = Int(submitTrimmed),
                number >= 1, number <= choice.candidates.count
            {
                actionController.choose(choice.candidates[number - 1])
                clearQuerySilently()
            } else if chat.sessionItems.isEmpty,
                selectedConversationIndex >= 0,
                selectedConversationIndex < filteredConversations.count
            {
                // A highlighted session opens; otherwise Enter starts a new chat.
                openConversation(filteredConversations[selectedConversationIndex])
                clearQuerySilently()
            } else if !submitTrimmed.isEmpty {
                // Routing (incl. file-recall detection) lives in the Rust-core
                // ladder; a files decision comes back via recallRequest.
                recordAIPrompt(submitTrimmed)
                // The turn owns its attachments: handed over here, cleared with
                // the input so they never leak into the next message.
                actionController.attachments = attachments
                actionController.submitExplicitAIQuery(submitTrimmed)
                clearQuerySilently()
                clearAttachments()
            }
            DispatchQueue.main.async { isQueryFocused = true }
            return
        }

        if isCommandMode {
            if activeCommandID == AppConstants.Launcher.Command.kill, let selectedNum = selectedKillSuggestionIndex {
                if let candidate = killSuggestions.first(where: { $0.number == selectedNum }) {
                    askToKill(candidate)
                    logUIEvent(
                        "kill submit -> pending from selected index num=\(selectedNum) candidate=\(candidate.displayName) pid=\(candidate.pid)"
                    )
                } else {
                    selectedKillSuggestionIndex = nil
                    logUIEvent("kill submit -> stale selection num=\(selectedNum), fallback action")
                    runCommandModeAction()
                }
            } else {
                runCommandModeAction()
            }
        } else {
            let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
            if let cmd = extractInlineCommand(from: trimmed), !cmd.hasSpace {
                enterCommandMode(commandID: cmd.id, prefilledInput: "")
            } else if let translationCommand = extractTranslationQuery(from: trimmed) {
                handleTranslation(command: translationCommand)
                isQueryFocused = true
            } else if themeStore.settings.aiEnabled, !trimmed.isEmpty, escalationBeatsSelection,
                !aiAnswer.isActive
            {
                // Never while the answer card is answering: re-asking an
                // answered question in chat is noise, not help.
                // Dead-end Enter (nothing real to open): escalate to the AI
                // surface - the same routing ladder with its confirm gates - so
                // the `>` prefix stays optional knowledge. Auto-seeded web-search
                // rows don't count as "found something" (Cmd+Enter still
                // web-searches); a URL/calc/prefix/result row keeps Enter.
                // Deliberately NOT gated on backendResults: those lag a
                // debounce behind the input, and an Enter with no selection
                // would otherwise do nothing at all.
                escalateToAIMode(with: trimmed)
            } else {
                openSelectedApp()
            }
        }

        DispatchQueue.main.async {
            isQueryFocused = true
        }
    }

    func runCommandModeAction() {
        let resolvedCommand =
            commandCatalog.first(where: { $0.id == (activeCommandID ?? "") })
            ?? commandCatalog.first(where: { $0.id == commandNamePart.lowercased() })
            ?? commandCatalog.first(where: { $0.id == selectedCommandID })

        guard let resolvedCommand else {
            setCommandError("Unknown command. Try /shell, /calc, /kill, or /sys")
            return
        }

        switch resolvedCommand.id {
        case AppConstants.Launcher.Command.shell:
            guard !commandArgsPart.isEmpty else {
                setCommandError("Usage: /shell <command>", style: .info)
                return
            }
            commandFeedback = "Running..."
            ShellCommand.run(commandArgsPart) { [self] message in
                commandFeedback = message
                isQueryFocused = true
            }
        case AppConstants.Launcher.Command.calc:
            guard !commandArgsPart.isEmpty else {
                setCommandError("Usage: /calc <expression>", style: .info)
                return
            }
            let result = bridge.calcEval(expr: commandArgsPart)
            if let calculation = result.calculation {
                commandFeedback = "Result: \(calculation.display)"
                NSPasteboard.general.clearContents()
                // The clipboard gets the paste-safe raw value, not the
                // comma-grouped display text.
                NSPasteboard.general.setString(calculation.raw, forType: .string)
            } else {
                setCommandError(result.error ?? "Invalid expression")
            }
        case AppConstants.Launcher.Command.kill:
            let searchTerm = commandArgsPart.trimmingCharacters(in: .whitespacesAndNewlines)
            let matched = KillCommand.suggestions(searchTerm: searchTerm, processes: processModel.candidates)
            logUIEvent("kill action search='\(searchTerm)' matches=\(matched.count)")

            if matched.isEmpty {
                commandFeedback = "No matching processes"
            } else if searchTerm.isEmpty {
                let appList = matched.map { candidate in
                    "\(candidate.number). \(candidate.displayName) (PID: \(candidate.pid))"
                }
                commandFeedback = "Running apps:\n" + appList.joined(separator: "\n") + "\n\n/kill <name or number>"
            } else if matched.count > 1 {
                let list = matched.map { candidate in "\(candidate.number). \(candidate.displayName)" }
                commandFeedback = "Multiple matches:\n" + list.joined(separator: "\n") + "\n\nBe more specific."
            } else {
                let candidate = matched[0]
                selectedKillSuggestionIndex = candidate.number
                askToKill(candidate)
                logUIEvent("kill action -> pending single candidate=\(candidate.displayName) pid=\(candidate.pid)")
            }
        case AppConstants.Launcher.Command.sys:
            commandFeedback = ""
        default:
            setCommandError("Unsupported command")
        }
    }

    func setCommandError(_ message: String, style: BannerStyle = .error) {
        commandFeedback = message
        showBanner(message, style: style)
    }

    func askToKill(_ candidate: KillCommand.Candidate) {
        askToKill(
            pid: candidate.pid,
            name: candidate.displayName,
            icon: themeStore.namedProcessIcon(forPID: candidate.pid) ?? candidate.icon
                ?? NSWorkspace.shared.icon(for: .application),
            detail: candidate.detail,
            kill: { runKillCommand(candidate: candidate) }
        )
    }

    private func runKillCommand(candidate: KillCommand.Candidate) {
        logUIEvent("kill execute candidate=\(candidate.displayName) pid=\(candidate.pid)")
        KillCommand.kill(pid: candidate.pid, name: candidate.displayName) { message, killed in
            commandFeedback = ""
            showBanner(message, style: killed ? .success : .error)
            logUIEvent("kill completion message='\(message)'")
            selectedKillSuggestionIndex = nil

            if killed {
                recentlyKilledPIDs.insert(candidate.pid)
                DispatchQueue.main.asyncAfter(deadline: .now() + 10.0) {
                    recentlyKilledPIDs.remove(candidate.pid)
                }
            }
            scheduleKillListRefresh()
        }
    }

    func selectCommand(_ commandID: String) {
        pendingConfirm = nil
        selectedKillSuggestionIndex = nil
        if commandID != AppConstants.Launcher.Command.kill {
            recentlyKilledPIDs.removeAll()
        }
        activeCommandID = commandID
        selectedCommandID = commandID
        commandInput = ""
        commandFeedback = "Selected /\(commandID)"
        requestCommandInputFocusIfNeeded()
    }

    /// Single gate for the command sidebar; a future split-mode setting plugs in
    /// here. /pomo standby hides it to keep focus on the clock + music card.
    var showsCommandSidebar: Bool {
        if isCompactLayout { return false }
        let pomoStandby =
            activeCommandID == AppConstants.Launcher.Command.pomo
            && PomoSharedState.shared.idle
        return !pomoStandby
    }

    @ViewBuilder
    var commandModeView: some View {
        // Fixed sidebar width - the launcher window is non-resizable
        // (minWidth 620) so the previous GeometryReader-driven formula
        // (`max(170, usableWidth * 0.25)`) always evaluated to 170 in
        // practice. GeometryReader inside a hidden-titlebar window
        // re-measures during AppKit layout passes (including window
        // drag), which caused visible flicker on this screen. Drop it.
        let splitSpacing: CGFloat = 8
        let dividerWidth: CGFloat = 1
        let leftWidth: CGFloat = 170

        HStack(spacing: splitSpacing) {
            if showsCommandSidebar {
                CommandListView(
                    commands: commandCatalog,
                    selectedID: selectedCommandID,
                    activeID: activeCommandID,
                    themeStore: themeStore,
                    onSelect: selectCommand
                )
                .frame(width: leftWidth)
                .frame(maxHeight: .infinity, alignment: .topLeading)
                // Keeps the row tooltip above the panel drawn after it.
                .zIndex(1)

                Rectangle()
                    .fill(themeStore.dividerColor())
                    .frame(width: dividerWidth)
                    .padding(.vertical, 2)
            }

            VStack(alignment: .leading, spacing: 6) {
                if let activeCommand {
                    if activeCommandAcceptsInput {
                        CommandInputBar(
                            text: $commandInput,
                            command: activeCommand,
                            isQueryFocused: $isQueryFocused,
                            themeStore: themeStore,
                            onSubmit: handleSubmit
                        )
                    } else if activeCommandID != AppConstants.Launcher.Command.pomo
                        && activeCommandID != AppConstants.Launcher.Command.todo
                    {
                        // /pomo and /todo render their own header inside
                        // their panels, so skip the redundant outer one.
                        CommandHeaderBar(
                            command: activeCommand,
                            themeStore: themeStore,
                            subtitle: "Read-only command"
                        )
                    }
                }

                ZStack(alignment: .topLeading) {
                    // Command mode now has a solid opaque backdrop at
                    // the launcher level (themedBackground branches on
                    // isCommandMode), so the previous outer panel-fill
                    // RoundedRectangle isn't needed - its only purpose
                    // was layering a card over the visualEffect blur,
                    // which is no longer present here. Each command
                    // owns its own card-style backdrops where wanted.

                    if activeCommandID == AppConstants.Launcher.Command.kill {
                        let defaultKillEmptyMessage = "No matching processes"

                        KillCommandView(
                            suggestions: Array(killSuggestions),
                            selectedIndex: selectedKillSuggestionIndex,
                            emptyMessage: commandFeedback.isEmpty ? defaultKillEmptyMessage : commandFeedback,
                            themeStore: themeStore,
                            onSelect: { candidate in
                                askToKill(candidate)
                                selectedKillSuggestionIndex = candidate.number
                            }
                        )
                        .onAppear {
                            if selectedKillSuggestionIndex == nil {
                                selectedKillSuggestionIndex = killSuggestions.first?.number
                            }
                        }
                        .padding(8)
                    } else if activeCommandID == AppConstants.Launcher.Command.sys {
                        SystemInfoView(themeStore: themeStore)
                            .padding(8)
                    } else if activeCommandID == AppConstants.Launcher.Command.speed {
                        SpeedTestView(controller: speedTest, themeStore: themeStore)
                            .padding(8)
                    } else if activeCommandID == AppConstants.Launcher.Command.pomo {
                        PomoView(themeStore: themeStore)
                            .padding(2)
                    } else if activeCommandID == AppConstants.Launcher.Command.todo {
                        TodoView(themeStore: themeStore, showMessage: showMessage)
                            .padding(2)
                    } else {
                        VStack(alignment: .leading, spacing: 0) {
                            CommandFeedbackView(
                                message: liveCommandPreview
                                    ?? (commandFeedback.isEmpty
                                        ? AppConstants.Launcher.commandEmptyMessage : commandFeedback),
                                themeStore: themeStore
                            )
                            Spacer(minLength: 0)
                        }
                        .padding(10)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}
