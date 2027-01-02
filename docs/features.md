# Feature Status

This document tracks what `look` supports today and what is planned next.

## Product pillars

- keyboard-first launcher UX
- low-latency local search
- practical ranking and personalization
- focused built-in tools (not plugin-first)
- predictable behavior with clear controls

## Available now

### Core search and launch

- app/file/folder search from one input
- scoped query prefixes: `a"`, `f"`, `d"`, `r"`, and `rc"` (recent files/folders, newest first - blends opened-through-Look with recently added/changed on disk)
- path-fragment friendly matching (slash-biased queries)
- URL-like queries (no prefix): typing a URL offers an **Open in browser** row. Structural URLs rank first; a bare `host.tld` stays after local results even with a query or fragment. Opened URLs return as frecency-ranked **Recently opened** rows
- arithmetic queries (no prefix): typing an expression (`2+2`, `sqrt(16)`, `200*15%`) pins a **Calculator** row above every other result; shape decides whether something counts as math, not spacing, so a date, a resolution, or a ratio (`20-05-2026`, `1920x1080`, `16:9`) is left alone. `Enter` or a click copies the value and hides the launcher; clipboard history shows the worked expression (`2+2 = 4`) but still pastes just the value. Shared `core/calc` engine on macOS, Linux, and Windows
- open with `Enter`, reveal in Finder with `Cmd+F`
- copy selected file/folder path/content handle with `Cmd+C`
- multi-pick files/folders with `Cmd+P` (toggle); picked set is mirrored to the system pasteboard for paste anywhere. `Cmd+Shift+P` clears the set
- paste the selected file/folder, or the whole picked set, straight into the app you came from with `Cmd+I` / `Ctrl+I`: a file manager or chat app gets the items, a text field gets the paths
- move selected file/folder (or all picked items) to the Trash with `Cmd+D` - recoverable, no confirmation (macOS only for now)
- quick folders: a query that matches part of a home folder's name (Desktop, Documents, Downloads, Pictures, Movies or Videos, Music) or Applications (macOS) pins that folder above the results. `quick_folders_enabled=false` turns the pins off, Trash included, and leaves folders to the file index
- pinned **Trash** quick folder (type `trash`): `Enter` opens it in Finder, its preview shows the item count with an icon that reads empty or full to match (macOS), and `Cmd+D` empties it via Finder (confirmed, since it's permanent)
- preview pane: text/image file previews, markdown drawn as headings, lists and fenced code rather than shown as source, plus folder previews listing the immediate children (folders first, capped at 30, click to open)
- hide the selected app from Look with `Cmd+Shift+H` / `Ctrl+Shift+H` so it stops appearing in results
- run the selected app as administrator with `Ctrl+Shift+Enter` (Windows only, triggers a UAC prompt)
- launch a new instance of the selected app with `Ctrl+N` or from the `Ctrl+K` menu (Windows and Linux). `Enter` raises the app's open window; this starts it again, and the app decides whether that opens a new window
- process search with `ps"` prefix: `Enter` measures the selected process's CPU on demand, `Cmd+D` / `Ctrl+D` kills it (macOS asks first), `Cmd+C` / `Ctrl+C` copies its PID. Rows show `Port:` for any listening port, and typing a port number matches the process that holds it. Typing scores a cached snapshot, so the process table is walked only on entering the mode and after a kill

### Clipboard and translation

- clipboard history mode with `c"` prefix
- clipboard history (recent text clips, size set by `clipboard_history_limit`, default 10, range 10 to 100); file/folder copies are excluded. History survives a quit: macOS keeps it in the shared `look.db`, Linux and Windows in `look/clipboard.json` under the user data directory, readable by that user only. A copy a password manager marks as secret is never recorded, and `clipboard_history_enabled=false` (Linux and Windows) stops the recording and deletes what was kept
- copied-image history with `ci"` prefix: thumbnail rows named after the app the copy came from, or `Image from screen` on a session that will not say which window was in front (GNOME and KDE Wayland); each image is stored as a PNG in a `clipboard-images` folder in Look's data directory, size set by `clipboard_image_limit` (default 20, range 5 to 50)
- paste the selected clip straight into the app you came from with `Cmd+I` / `Ctrl+I`, text and images alike; the clip stays on the clipboard
- remove the selected clipboard history item with `Cmd+D` / `Ctrl+D`
- quick translation with `t"...`
- dictionary lookup panel with `tw"...`

### AI answers and web suggestions (macOS, Linux, Windows)

- optional, **on by default**; toggle with `ai_enabled` in `~/.look/config` or the Settings panel
- **answer card**: a question, an entity with no local match (e.g. `sir alex ferguson`), or an instant-answer pattern (weather/currency/crypto) shows a Spotlight-style card. Sources resolve concurrently and render as they arrive - DuckDuckGo, then Wikipedia (arithmetic no longer answers here; it has its own pinned row above the results - see Core search and launch). On macOS it falls back to a streaming on-device **Apple Intelligence** answer when no web source hits. In the knowledge-lookup view the card sits in a two-column layout with the suggestion list
- **search suggestions**: DuckDuckGo autocomplete rows appear under the results for plain text queries (2+ chars); `Enter` on one runs a web search, as does `Cmd+Enter` on the query. `web_search_engine` picks `google`, `duckduckgo`, `bing`, or an `http(s)://` URL template with `%s` (Google by default; a value Look does not accept is shown in red in Settings and searches use Google until it is fixed)
- **model interpretation** *(macOS)*: when a natural-language query finds nothing locally, the model turns the phrasing into a *structured* file query (type, time, place) and re-searches - never a rewritten query string, never overriding results already on screen. Results say when they were interpreted, or when the search had to be relaxed to find near-misses
- **personal answers**: schedule questions ("what's on my calendar this week?") answer from your calendar itself - deterministic, instant, and never sent to a web source
- **platform note**: the web answer card and search suggestions run on macOS, Linux, and Windows (the latter two via the gpui `apps/linows/` app), sharing the `look-answers` core engine. The on-device LLM (model interpretation + the Apple Intelligence answer fallback) is **macOS-only** - there is no on-device model on Linux/Windows. The `ai_enabled` key is shared so the same toggle gates web answers on Linux/Windows and both web + on-device features on macOS
- network note: while AI is on, the answer card's web sources and the search suggestions send the typed query to those services. The on-device model itself makes no network calls. `ai_enabled = false` turns off the answer card's web sources and the search suggestions; an explicit web search (`Cmd+Enter` / `Ctrl+Enter`) still opens the engine chosen by `web_search_engine`, whatever the AI setting

### AI actions and chat (macOS)

- **the `>` session**: type `>` to switch the panel into a conversation - actions, questions, and streamed answers stack together. `Esc` leaves, `Cmd+Z` undoes, `Cmd+.` stops a generation without ending the session. Past conversations are listed, searchable, and resumable
- **calendar and reminders**: add, move, cancel, complete, remove, snooze, and block focus time, in plain language ("move my dentist to friday"). Every change previews first and confirms with `Enter`, then `Cmd+Z` undoes it. Adding an event that already sits on that day says so instead of quietly duplicating it
- **`@` for exact times**: `>add lunch @ 1pm` skips the model entirely - instant, deterministic, and works with no capable model configured
- **join a meeting**: typing `join` in `>` opens the next meeting and says which one; in the main bar it pins a "Join <meeting>" row for the next Teams, Zoom, Google Meet, Webex, Jitsi, GoToMeeting, or Whereby meeting on your calendar, and `Enter` opens it. Name one to skip past the sooner one (`join standup`, `join design review`); a name that matches nothing shows no row, which is what keeps `join two pdfs` an ordinary file search. Looks two days ahead, so a meeting tomorrow says "tomorrow 14:30" rather than counting minutes. Deterministic and model-free: the invite already carries its join link, so Look reads it out of the event rather than calling any API. A meeting already under way beats one starting sooner. Online accounts work through macOS Calendar (System Settings > Internet Accounts); Look itself makes no network call
- **call and message**: `call mom`, `facetime sarah`, `message alex`, `call mom on iphone`. Matches the name against Contacts and opens FaceTime or Messages by URL scheme - no API, no network. Always lists what it found before anything rings, so a wrong pick never calls the wrong person - the row you read is the confirmation. Works in `>` and in the main bar, where each way to reach them is its own row. Needs Contacts access (Settings > AI > Permissions)
- **no prefix needed**: typing an instruction in the main bar works too. The plan appears as the first result row and one `Enter` runs it
- **file recall**: "pdfs from last week", "files added to desktop" search your index by type, time, and place
- **text-ops**: "summarize", "translate to german", "make this shorter" transform whatever you copied. Pick a file first (`Cmd+P`), or `@`-mention one while typing, and they transform that file instead. Text files, source code, and PDFs; an oversized file says how much of it was read rather than quietly summarizing the first part. A PDF that is a scan, is password-protected, or decodes to junk is refused by name - summarizing garbage would read exactly like a real answer
- **remembered facts**: "remember I prefer metric" stores a durable fact the assistant sees on every turn. Only you can write these - the model never can
- **requires a capable provider** for the natural-language paths: Ollama with a pulled model (Settings > AI), local by default but usable against a remote host. Apple Intelligence handles answers but is too small to plan actions; the `@` forms keep working regardless
- **privacy**: prompts go to whichever provider you select, so a remote host or cloud-routed model receives them over the network. Your calendar, clipboard, and remembered facts are held to a stricter rule: attached only when inference is on this machine, unless you explicitly allow remote context in Settings

### Command mode

- `Cmd+/` command mode entry, or inline `:cmdid` shortcut from the home screen (e.g. `:calc 2+2`, `:kill chrome`, `:pomo`); space after a known command id triggers a live switch with args pre-filled
- built-in commands: `calc`, `pomo`, `todo`, `speed`, `kill`, `shell`, `sys`
- `pomo`: pomodoro focus timer with editable session list, three timer styles (Modern Ring / Vintage Dial / Minimal Text), shuffled background-music folder, menu-bar mini-timer, 5s standby fade, "ending soon" alert at 10s remaining
- `todo`: daily tasks grouped by date (3 unfinished per day by default, `todo_task_limit` in the config picks 1 to 20, 3 upcoming groups, past days stay non-editable, unfinished tasks 1-3 days late show an `EXTENDED` badge and can still be completed, tasks more than 3 days late show `OVERDUE`, fuzzy search over tasks and dates, manual save) plus a Stats page: weekly/monthly completion donuts, streak, 30-day trend, GitHub-style year heatmap. Today's done/total shows as a clickable stat in the home hint bar. Undo and redo with `Cmd+Z` / `Cmd+Shift+Z` over the last 50 task changes, saved or not. Stored in the shared `look.db` (`core/todo`), one-year retention
- `speed`: internet speed test on a live dial - download and upload as counter-rotating comets on a log scale (1 Mbps to 1 Gbps), latency at the centre pulsing once per round trip, plus LAN/public addresses (public masked by default, both click-to-copy), ISP, location, and a plain-language read of the result. Measurement is shared (`core/netspeed`): a latency probe plus four parallel curl streams per direction against Cloudflare's keyless endpoints, falling back to the nearest of several public test mirrors when Cloudflare rate-limits the connection. Runs on open (reusing a reading under a minute old) and on `R`, never on a timer
- calc parser (`core/calc`, shared by every shell) supports exponent (`^`), factorial (`!`), constants (`pi`, `e`), math functions (`sqrt`, `abs`, `round`, `floor`, `ceil`), `%` shorthand while keeping modulo, implicit multiplication (`2pi`, `3sqrt(9)`), comma-grouped and scientific-notation input (`1,500`, `1e6`), typographic operators and fractions (`3 × 4`, `10 ÷ 2`, `5 − 1`, `1½ + ¼`), and aliases `x`/`:`/leading `v` (multiply, divide, `sqrt`) honored wherever they land inside `/calc` (`1920x1080`, `16:9`) - results are limited only by what an `f64` can represent, not an artificial ceiling
- kill flow with explicit confirmation and process-by-port lookup (`:3000` / `port 3000`)
- warning cue when shell input contains `sudo`

### Running apps switcher

- an icon row rendered on the right half of the search bar: when enabled, the search field takes the left half and the running-app icons occupy the right (right-aligned, growing leftward as more apps open). Apps are capped at 9, sorted alphabetically and **stable** - positions don't shuffle when you switch apps
  - **macOS**: from `NSWorkspace.shared.runningApplications`, filtered to regular apps
  - **Linux**: from `/proc` scan, filtered by what GNOME Shell's `Shell.AppSystem.get_running()` considers a windowed app (via Look's GNOME extension on Wayland) or by `wlr-foreign-toplevel` / X11 client-list / desktop-hints on other compositors
  - **Windows**: from running-window enumeration via Win32
- on the home screen, activation: `Cmd`+badge digit (macOS) / `Alt`+badge digit (Linux, Windows). In command mode, `Cmd+1`..`Cmd+7` / `Ctrl+1`..`Ctrl+7` keep their existing command-catalog semantics
- badge labels follow an ergonomic outer-first layout: with N running apps we consume the easiest-to-reach keys first (`1, 2, 3, 9, 8` before `4`, then `7`, then `6`, then `5`). 5 running apps → badges `1, 2, 3, 8, 9`; 9 running apps → all of `1`..`9`
- focus paths: macOS = `NSRunningApplication.activate()` with Dock-style reopen for windowless apps; Linux = GNOME Shell extension D-Bus on GNOME Wayland, `wlr-foreign-toplevel-management` on sway/Hyprland, niri IPC on niri (focuses and scrolls to the window's workspace), `i3-msg` on i3, `_NET_ACTIVE_WINDOW` (x11rb) on other X11 WMs; Windows = `SetForegroundWindow` via window handle
- click on an icon also switches; hover shows app name + shortcut tooltip; active app has an accent ring
- the row is one of several things that end of the bar can hold. `Settings > Appearance > Search Bar` picks between the running apps, up to nine apps pinned from their rows' actions menu (`Pin to bar`), one of today's unfinished tasks with the day's count (a click opens `/todo`), the first line a command of yours prints, or nothing. Saved as `bar_slot` (`running`, `pinned`, `todo`, `script`, `none`), `pinned_apps` and `bar_script`. A config without `bar_slot` keeps what `running_apps_placement` gave it (`none` = nothing, any other value = running apps). The window is a single fixed size and never resizes for the slot
- only the running and pinned apps take the activation digits; `Nothing` gives the search field the whole bar
- the script runs each time the launcher opens and each time the config is reloaded or saved, for 2 seconds at most; a trigger that arrives while the same command runs joins that run; the bar shows its last line until the new one arrives, and stays empty when it fails or prints nothing
- AI mode (`>`) hides the row too, and hands `Cmd+1`..`Cmd+9` plus `Cmd+0` to the conversation list: the digit opens the session carrying that chip. Ten chips is the ceiling (a `Cmd` chord is one keypress), so the list shows ten and older sessions are found by typing

### Super actions

- a control strip on the empty home screen (no query typed) with system toggles, one-shot actions and read-only info tiles
- the tile set, sizes and mnemonics come from the shared `core/qactions` catalog, so macOS, Linux and Windows render the same strip; only the native state reads and control paths differ. On Linux the strip works across GNOME, KDE and tiling WMs including i3
- the arrangement is the user's, in `~/.look/super-actions.toml`: a drawing of the grid where each line is a row and each name a cell. Repeat a name to make a tile span, `.` for a deliberate gap, delete a name to hide that tile, up to five rows and six columns. Each role has a minimum size (`look_qactions::min_span`: L slot 2x2, weather 1x2, now playing 2x1); drawn under it the tile is dropped rather than clipped. Seeded on first run with the default layout, so the file documents itself; `rm` it to reset. Resolved once in the core, so both shells place from the same coordinates and neither works out a span for itself
- a drawing that cannot be trusted never yields an empty strip: a bad tile is dropped and the rest renders, a structural error falls back to the whole default, and either way the reason is reported in the window and on stderr
- tiles: L slot (Pomodoro session > remaining todos > clock), Bluetooth, Wi-Fi, Battery, Theme, Keep Awake, Screensaver, Weather, Mic, Restart, Shut Down, Now Playing
- activation: click a tile, or press the platform modifier + its highlighted letter - `Cmd` (macOS) / `Alt` (Linux, Windows): `B` Bluetooth, `W` Wi-Fi, `T` Theme, `K` Keep Awake, `S` Screensaver, `M` Mic, `R` Restart, `D` Shut Down, `P` Now Playing play/pause
- Restart and Shut Down arm on the first press and fire on the second; `Esc` (macOS) or the auto-disarm timeout cancels
- Battery, Weather and the L slot are read-only
- with a background image set, each tile shows the slice of it behind its own area under a frosted overlay, so the bar and the strip read as one picture (macOS)
- toggled on/off via `Settings > Appearance > Super Actions`. Persisted as `super_actions_enabled` in `~/.look/config`. Off by default; turn it on here to show the strip
- off hides the strip and disables its mnemonics

### Preferred tools and row actions (v0.6.12)

- `Cmd+K` / `Ctrl+K` on a file, folder, or app row opens an action menu listing what Look can do to it (open, edit, terminal here, reveal, copy path), each with its chord and the declared tool's name
- **Edit** (`Cmd+E`) and **Open terminal here** (`Cmd+T`) act through tools named in `~/.look/config`: `text_editor`, `code_editor`, `terminal`, `file_manager`
- a value is a tool name, never a command with its own arguments; Look owns how each tool is driven, including running a terminal editor inside the declared terminal
- `text_editor` on a file row, `code_editor` on a folder row; declaring only one of the two covers both
- terminal here opens the folder itself, or a file's parent; app rows get neither verb, reveal still applies
- `file_manager` retargets `Cmd+F` to the containing folder; left undeclared, the platform's own manager selects the file itself
- declare nothing and nothing changes: every undeclared key means the system default
- a value that cannot work explains itself (a terminal editor with no `terminal`, a terminal named as `text_editor`, Warp/Hyper which cannot be told to run a command)
- shared `core/tools` catalog and command composition on macOS, Linux, and Windows; resolving a tool to an installed app and spawning it are native per shell. See [Preferred tools](https://noah-code.com/docs/look#configuration-preferred-tools)

### User-declared sources (v0.6.12)

- your own rows from TOML files in `~/.look/sources/`, indexed and ranked alongside apps and files, with their own usage history
- as many `.toml` files as you like in that directory, merged into one set of blocks (ids unique across all of them, `then` resolves across files); `LOOK_SOURCES_DIR` repoints the directory for dotfiles kept elsewhere
- commands are shell text run by the user's login shell (`$SHELL -lc` on Unix, `cmd /D /S /C` on Windows), so a block can call the user's own script in any language; non-POSIX shells (fish, nu) fall back to `/bin/sh` rather than failing per-command
- five block kinds, one producer key each: `do` (one row that performs steps), `dir` (children of one or more directories), `file` (lines of a text file), `run` (lines a command prints), `connect` (a program Look keeps running, which sends rows whenever it likes so they change without a reload)
- `dir` rows stay real files and folders, so preview, reveal, copy, and the file verbs keep working on them
- per-block verbs (`open`, `edit`, `terminal`, `reveal`) overriding the global preferred tools for that block's rows only
- `then` targets reached with `Cmd+K` / `Ctrl+K`: a target that performs steps is an action, a target that produces rows is a drill-down (levels stack 5 deep, `Esc` walks back)
- `applies` on a `do` block makes it an action on rows it did not produce: `"files"` / `"dirs"` / `"paths"` / `"apps"`, or `{ ext = [...] }` / `{ match = [...] }`, so a verb joins the `Cmd+K` menu of every matching row the index already found. Appended after the built-in verbs, capped at 10 per row, ordered by `bias`
- placeholders in every declared command (`{id}`, `{title}`, `{path}`, `{dir}`, `{query}`, `{parent.*}`), shell-escaped on substitution, plus `LOOK_ID` / `LOOK_TITLE` / `LOOK_PATH` in the environment
- `{arg}` in a producer makes the block one you type into: `newnote Meeting with Bob` runs it with `Meeting with Bob` as the argument, the row leads the results and shows what it will use. The opening word is the block's name or an alias
- `:url` on any placeholder (`{path:url}`) percent-encodes the value for a command that builds a URL, since shell quoting protects the shell and not the query string: a file called `Notes & ideas (draft).md` would otherwise end the URL early. An encoded value is the one thing not shell-quoted, because the encoding already left nothing a shell reads as punctuation, so the URL can be written inside quotes as it must be
- `confirm` question before a destructive block acts; `preview` command whose output fills the right panel for the selected row
- `Enter` on a block that lists goes into it and the list filters as you type; `scope = true` also lets its name narrow a search from the main list (`obsnote inv`)
- row wire formats: tab-separated lines (`id<TAB>title<TAB>subtitle`) or `format = "json"` for per-row `path` and `icon`
- an executable dropped in the sources directory is a `run` block with everything inferred, no declaration needed
- `aliases`, `bias`, `icon`, and `enabled` per block; unknown keys reported, never fatal
- `run` rows are refreshed on reload (`Cmd+Shift+;`) and cached in `~/.look/cache/rows/`, so a failed command keeps the last good rows and their ranking
- a second directory, `~/.look/connectors/`, read with the same schema, for manifests an app installs rather than ones you write. A manifest's blocks are namespaced by its file name (`[notes]` in `myapp.toml` is `myapp.notes`), so an app cannot collide with your own blocks and uninstalling it is one file. `LOOK_CONNECTORS_DIR` repoints it
- `Settings > Extend` lists every declaration loaded from both directories with what each block needs to work here, a connector's recent trouble in its own words (so a connector that is down says why, rather than only on stderr), and turns one off (`enabled = false`, written into the file) or moves it to the Trash. Removing is offered for your own files only, since an app rewrites its own manifest
- **Browse lookbook** in `Settings > Extend` (macOS, Linux, Windows): the [lookbook](https://github.com/kunkka19xx/lookbook) catalog as cards, each saying whether it works on this platform, which required programs are missing, and linking its README. Install reads the declaration first (its commands, what will need changing here, the values its `[[setup]]` fields ask for), writes declarations to `~/.look/sources/` and helper scripts to `~/.look/bin/`, and reloads; an entry already present reads Reconfigure and names the files it would replace. The catalog is fetched only while the tab is open
- `[[setup]]` fields in a shared declaration name the values the install sheet asks for (folder, file, text, or choice), filled in by rewriting only that value so comments survive
- a `preview` that prints a JSON array of `fields` / `list` / `text` / `code` / `markdown` blocks is drawn as a layout; any other output stays text
- on Linux and Windows, `~/.look/sources/` and `~/.look/connectors/` are watched and a changed `.toml` reloads the sources by itself; macOS reloads on `Cmd+Shift+;`
- shared `core/sources` engine on macOS, Linux, and Windows. See [`docs/user-sources.md`](user-sources.md)

### Settings and runtime config

- launch modes: `lookapp <mode> [term]` opens straight into a mode from a keybinding (18 modes with aliases, `lookapp clipboard`, `lookapp calc 2+2`), plus `--toggle`, `--mode`/`--query`, `--list-modes`, and `reload-config`. Parsed in `core/engine/src/modes.rs` so a name means the same thing on every platform
- in-app settings panel (`Cmd+,`, or the `Cmd+Shift+,` it shipped with)
- local config file `~/.look/config`
- runtime reload (`Cmd+Shift+;`)
- rebindable launcher hotkey: record one in `Settings > Shortcuts` (macOS, Windows) or set `launcher_hotkey` in `~/.look/config`; `none` frees the key for your own binding of `lookapp --toggle`
- rebindable in-app shortcuts (macOS, and the gpui build on Linux and Windows): every modifier chord in `Settings > Shortcuts`, grouped as the help screen is - click a key capsule, press a new chord, Save Config. Stored as `shortcut_<group>_<action>` in `~/.look/config`, the same keys on every platform, and only what you changed is written. Structural keys (Enter, Esc, Tab, arrows, Y/N confirmations) stay fixed
- 9 built-in theme presets (Catppuccin, Tokyo Night, Rose Pine, Gruvbox, Dracula, Kanagawa, Kindle, Liquid, Custom)
- Christmas decorations over any theme: snow, lights, a snowman in the search bar (`christmas_decorations`, amount of snow in `christmas_snow`)
- two window layouts, `layout=split` (results beside a preview) and `layout=compact` (Spotlight-width, results list alone)
- Behind-window blur requested from the compositor where it exists (macOS material; KDE / Hyprland / Niri on Linux; Windows 11 with transparency effects on), clear glass everywhere else
- query alias presets in `~/.look/config` for app + System Settings intent expansion (`alias_note`, `alias_code`, `alias_term`, `alias_chat`, `alias_music`, `alias_brow`)
- in-app config reset (`Settings > Advanced > Create Fresh Config`) with confirmation popup
- semantic color system with auto-derived text colors in Custom mode
- animations switch (`Settings > Appearance > Animations`, `animations_enabled`): off shows every change instantly on all three shells; on, the OS reduce-motion preference still applies (except on Windows, where that flag tracks the performance preset)
- a quieter launcher (macOS, and the gpui build on Linux and Windows): `hints_enabled=false` drops the hint line and the author link, and `search_placeholder` is the empty search field's text, exactly as written, so an empty value shows none
- indexing, UI, privacy/logging, launch-at-login controls
- immediate validation feedback for invalid settings input
- advanced extra scan directory controls (`file_scan_extra_roots`) with overlap/risky-root validation

### Backend and persistence

- SQLite-backed candidate + usage storage
- startup/index refresh pipeline for apps/files/settings
- dirty-aware incremental indexing via file-system events (`Cmd+Space` refresh-on-dirty)
- usage-event feedback loop for ranking updates
- Rust core: a C FFI bridge to the Swift shell on macOS, a direct crate dependency for the gpui shell on Linux and Windows

## In progress / near-term

- better coverage for deeper System Settings pages
- safer shell policy controls (more explicit execution guardrails)
- richer benchmark reporting (p50/p95/p99) for query/index paths
- tighter ranking calibration across title/subtitle/path signals

## Planned direction

- optional extension/plugin injection model (without bloating base UX)
- deeper per-desktop-environment polish across Linux compositors

## Out of scope for v1

- cloud-first workflows
- semantic/vector retrieval
- full content indexing of file bodies
- mandatory plugin ecosystem for core workflow
