import Foundation

/// Empty-state launchpad wiring: loads the shared tile catalog once, exposes
/// whether the launchpad is currently on screen, and routes Command-mnemonic
/// key presses to it. Rendering lives in `EmptyStateLaunchpadView`; the mock
/// interactive state lives in `LaunchpadController`.
extension LauncherView {
    /// The tiles alone, for everything that places or activates one.
    var launchpadTiles: [LaunchpadTileModel] { launchpadLayout.tiles }

    /// Decodes the shared launchpad layout once and wires the controller's
    /// banner sink. Idempotent, so it is safe to call from `onAppear`. Skipped
    /// entirely while Settings → Appearance → Super Actions is off.
    func configureLaunchpadIfNeeded() {
        guard themeStore.settings.superActionsEnabled else { return }
        if launchpadTiles.isEmpty {
            launchpadLayout = EngineBridge.shared.launchpadLayout()
            launchpadController.configure(tiles: launchpadTiles)
            // Once per process, not per open: this branch is the first load, so
            // a broken drawing says so when the launcher first appears without
            // nagging on every summon after that.
            showProblems(EngineBridge.shared.launchpadWarnings(), style: .warning)
        }
        // The controller cannot reach the view's banner directly; forward it.
        launchpadController.onBanner = { message, style in
            showBanner(message, style: style)
        }
    }

    /// Re-reads the layout, ignoring the "already loaded" guard above:
    /// arranging tiles is an edit-and-look loop, and without this every edit
    /// would appear to do nothing until the app restarted.
    ///
    /// Returns the warnings rather than showing them, so the caller folds them
    /// into one banner - a second banner would replace the config warnings
    /// before the user could read them.
    @discardableResult
    func reloadLaunchpad() -> [String] {
        guard themeStore.settings.superActionsEnabled else { return [] }

        let reloaded = EngineBridge.shared.launchpadLayout()
        // Most reloads are about something else entirely, and the drawing is
        // usually untouched. Comparing first keeps those from re-reading every
        // adapter for a grid that did not move.
        if reloaded != launchpadLayout {
            launchpadLayout = reloaded
            launchpadController.configure(tiles: reloaded.tiles)
            // A tile the drawing just added has never been read: its adapter
            // state is resolved on launcher open, so without this it would sit
            // on the placeholder until the window was closed and reopened.
            refreshLaunchpadState()
        }

        // Asked for even when nothing moved, because that is what a broken
        // drawing looks like: it falls back to the default, so the tiles are
        // unchanged and the warning is the only sign anything happened.
        return EngineBridge.shared.launchpadWarnings()
    }

    /// True while the empty-state launchpad is the visible content (empty query,
    /// not in command mode / settings / help). Gates the Command-mnemonic keys so
    /// they only fire when the strip is actually shown. Compact has no launchpad.
    var isLaunchpadActive: Bool {
        themeStore.settings.superActionsEnabled && !isCompactLayout && hidesResultsForEmptyQuery
            && !launchpadTiles.isEmpty && !isAIMode
    }

    /// Re-reads adapter-backed tiles and weather. Called on every open: the
    /// window is only ordered out, so `onAppear` fires once per process.
    func refreshLaunchpadState() {
        guard themeStore.settings.superActionsEnabled, !isCompactLayout else { return }
        Task { await launchpadController.refreshStates() }
        Task { await launchpadController.refreshWeather() }
        // Off the main thread; the strip draws from the cache meanwhile.
        Task { await launchpadController.refreshCustomValues() }
    }

    /// Builds and refreshes the launchpad when the Super Actions setting is
    /// switched on after the view already appeared, so the strip shows without a
    /// relaunch.
    func launchpadSettingChanged(enabled: Bool) {
        guard enabled else { return }
        configureLaunchpadIfNeeded()
        refreshLaunchpadState()
    }

    /// Routes a Command-mnemonic character to the launchpad. Returns true when a
    /// tile handled it (so the key monitor swallows the event).
    func handleLaunchpadMnemonic(_ character: Character) -> Bool {
        guard isLaunchpadActive else { return false }
        return launchpadController.handleMnemonic(character)
    }

    /// Cancels a pending Restart / Shut Down confirm on Escape. Returns true when
    /// a prompt was dismissed, so the monitor stops the key from also hiding the
    /// launcher.
    func cancelLaunchpadConfirmIfNeeded() -> Bool {
        guard isLaunchpadActive else { return false }
        return launchpadController.cancelConfirm()
    }
}
