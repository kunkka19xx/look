//! linows drawn by gpui-ce. The backend (`linows_backend`) does the work;
//! this binary owns the window, the hotkey, and the control socket.

// A GUI subsystem binary, or Windows opens a console beside the launcher.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod answers;
mod banner;
mod barslot;
mod bg;
mod bgimage;
mod bindings;
mod blocks;
mod blur;
mod clipwrite;
mod commands;
mod config_list;
mod confirm;
mod control;
mod controls;
mod elide;
mod fonts;
mod glyphs;
mod health;
mod help;
#[cfg_attr(target_os = "linux", path = "host/linux.rs")]
#[cfg_attr(windows, path = "host/windows.rs")]
mod host;
mod hotkey;
mod icons;
mod imagecache;
mod launcher;
mod launchpad;
mod levels;
mod modes;
mod motion;
mod pick;
mod picked;
mod pomo;
mod preview;
mod qactions;
mod query;
mod rowicon;
mod rows;
mod running;
mod search;
mod settings;
mod shortcuts;
mod snow;
mod speed;
mod theme;
mod todo;
mod update;

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use gpui::{
    App, AppContext, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, QuitMode, ScrollDelta, ScrollWheelEvent, TouchPhase, WindowBounds,
    WindowOptions, point, px, size,
};
use linows_backend::crash;
use linows_backend::health::HealthIssue;
#[cfg(target_os = "linux")]
use linows_backend::host::ClipForm;
use linows_backend::host::{Host, LauncherWindow};
use linows_backend::look_engine::modes as engine_modes;
use linows_backend::platform::IconCache;
use linows_backend::query_retention;
use linows_backend::state::AppState;

use launcher::{Launcher, Retained};

/// What reaches the main loop: from the hotkey, the control socket, and the
/// backend's hooks.
pub enum Command {
    Toggle,
    Show,
    Hide,
    /// `lookapp reload-config` from a second process.
    ReloadConfig,
    /// `lookapp <mode>`: open on that mode's query, whatever was left up.
    Launch(String),
    Query(String),
    /// Dev control: a keystroke handed to the launcher, so a probe can reach
    /// what a key reaches without synthesizing one at the compositor.
    Key(gpui::Keystroke),
    /// Dev control: a left button press and release, through the window's
    /// own dispatch, for what only a click reaches. Drag moves between the
    /// press and the release.
    Click(Point<Pixels>),
    Drag(Point<Pixels>, Point<Pixels>),
    /// Dev control: a wheel turn at a point, in lines, for what scrolls.
    Wheel(Point<Pixels>, f32),
    /// The index finished a refresh; the open query re-runs.
    Refresh,
    /// A declaration changed on disk; the engine reads the sources again.
    ReloadSources,
    /// The backend's setup problems changed; the sticky notice follows.
    Health(Vec<HealthIssue>),
    /// The backend wants the clipboard owned for these forms; the reply says
    /// whether the shell took it.
    #[cfg(target_os = "linux")]
    OwnClipboard(Vec<ClipForm>, std::sync::mpsc::SyncSender<bool>),
    Quit,
}

/// The control socket's prefix for a `lookapp <mode>` query.
const LAUNCH_COMMAND: &str = "launch ";
/// How long the backend waits for the main loop's clipboard answer before it
/// shells out instead.
#[cfg(target_os = "linux")]
const CLIPBOARD_REPLY_TIMEOUT: Duration = Duration::from_secs(2);
/// Long enough for the closed window's renderer to be dropped.
const TRIM_AFTER_HIDE: Duration = Duration::from_secs(1);
/// The spelling a text form carries first, see the backend's TEXT_TARGETS.
#[cfg(target_os = "linux")]
const TEXT_TARGET: &str = "text/plain;charset=utf-8";

/// `LOOK_PACE_PROBE=1`: a measurement instance. Logs a timestamp per frame
/// and the search timings for tools/pace.sh, and keeps off the hotkey.
pub fn probe_wanted() -> bool {
    std::env::var_os("LOOK_PACE_PROBE").is_some()
}

static STATE: OnceLock<AppState> = OnceLock::new();
static ICONS: OnceLock<IconCache> = OnceLock::new();
/// Set once a window has opened. A failure before that is fatal; after it the
/// shell has shown it can open one, so a failed summon is only logged.
static WINDOW_OPENED: AtomicBool = AtomicBool::new(false);

/// The engine and its watchers, one per process.
pub fn state() -> &'static AppState {
    STATE.get_or_init(AppState::new)
}

pub fn icon_cache() -> &'static IconCache {
    ICONS.get_or_init(IconCache::new)
}

/// Both backend hooks: a sender into the main loop and the visibility flag the
/// open and hide paths keep.
#[derive(Clone)]
pub struct Shell {
    tx: async_channel::Sender<Command>,
    visible: Arc<AtomicBool>,
    /// What the last hide left behind, for the retention rule to restore
    /// or drop on the next summon.
    retained: Arc<Mutex<Retained>>,
}

impl Shell {
    fn send(&self, command: Command) {
        let _ = self.tx.send_blocking(command);
    }
}

impl Host for Shell {
    fn index_ready(&self) {
        self.send(Command::Refresh);
    }

    fn health_changed(&self, issues: Vec<HealthIssue>) {
        self.send(Command::Health(issues));
    }

    fn sources_changed(&self) {
        self.send(Command::ReloadSources);
    }

    /// Text goes through gpui's clipboard on the main loop. A file or image
    /// copy needs its MIME types offered side by side, which gpui cannot do;
    /// the backend offers those over data-control and only lands here where
    /// that is missing, and `false` sends it on to wl-copy.
    #[cfg(target_os = "linux")]
    fn own_clipboard(&self, forms: Vec<ClipForm>) -> bool {
        if !forms.iter().all(|form| form.targets.contains(&TEXT_TARGET)) {
            return false;
        }
        let (reply, wait) = std::sync::mpsc::sync_channel(1);
        self.send(Command::OwnClipboard(forms, reply));
        wait.recv_timeout(CLIPBOARD_REPLY_TIMEOUT).unwrap_or(false)
    }
}

impl LauncherWindow for Shell {
    fn hide(&self) {
        self.send(Command::Hide);
    }

    fn hide_now(&self) {
        self.send(Command::Hide);
    }

    fn show(&self) {
        self.send(Command::Show);
    }

    /// A layer surface takes the keyboard on its own; the popup is focused at open.
    fn focus(&self) {}

    fn is_visible(&self) -> bool {
        self.visible.load(Ordering::Relaxed)
    }
}

/// The control channel. A second `lookapp` sends the launcher commands over
/// it; the dev commands also answer in a debug build or a probe instance.
fn serve_commands(tx: async_channel::Sender<Command>, summon: &str) -> std::io::Result<()> {
    let listener = control::bind(summon)?;
    // Read from this process, so a client cannot switch it on.
    let dev_allowed = cfg!(debug_assertions) || probe_wanted();
    std::thread::Builder::new()
        .name("look-control".into())
        .spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut text = String::new();
                if stream.read_to_string(&mut text).is_err() {
                    continue;
                }
                let Some(command) = parse_command(&text, dev_allowed) else {
                    continue;
                };
                if tx.send_blocking(command).is_err() {
                    break;
                }
            }
        })?;
    Ok(())
}

/// One message off the control channel. Without `dev_allowed` only what a
/// second `lookapp` sends is taken.
fn parse_command(text: &str, dev_allowed: bool) -> Option<Command> {
    // Untrimmed: a mode's prefix can end in a meaningful space.
    if let Some(query) = text.strip_prefix(LAUNCH_COMMAND) {
        return Some(Command::Launch(query.to_owned()));
    }
    let text = text.trim();
    let parsed = match text {
        "toggle" => Ok(Command::Toggle),
        "show" => Ok(Command::Show),
        "hide" => Ok(Command::Hide),
        "quit" => Ok(Command::Quit),
        engine_modes::RELOAD_CONFIG_COMMAND => Ok(Command::ReloadConfig),
        dev if dev_allowed => dev_command(dev),
        other => Err(unknown_command(other)),
    };
    parsed.inspect_err(|message| eprintln!("{message}")).ok()
}

fn unknown_command(text: &str) -> String {
    format!("unknown command {text:?}")
}

/// Dev control, standing in for input a probe cannot synthesize at the
/// compositor: `query <text>` fills the field so a results screenshot needs
/// no typing.
fn dev_command(text: &str) -> Result<Command, String> {
    let (name, rest) = text.split_once(' ').unwrap_or((text, ""));
    match name {
        "key" => gpui::Keystroke::parse(rest.trim())
            .map(Command::Key)
            .map_err(|err| format!("bad keystroke: {err}")),
        "query" => Ok(Command::Query(rest.to_owned())),
        "click" => match points(rest)[..] {
            [at] => Ok(Command::Click(at)),
            _ => Err("usage: click <x> <y>".into()),
        },
        "wheel" => {
            let numbers: Vec<f32> = rest
                .split_whitespace()
                .filter_map(|n| n.parse().ok())
                .collect();
            match numbers[..] {
                [x, y, lines] => Ok(Command::Wheel(point(px(x), px(y)), lines)),
                _ => Err("usage: wheel <x> <y> <lines>".into()),
            }
        }
        "drag" => match points(rest)[..] {
            [from, to] => Ok(Command::Drag(from, to)),
            _ => Err("usage: drag <x1> <y1> <x2> <y2>".into()),
        },
        _ => Err(unknown_command(text)),
    }
}

fn open(shell: &Shell, cx: &mut App) {
    if shown(cx) {
        return;
    }
    // The config is read at start and on reload, never here, as on macOS;
    // the files may have changed since the last summon.
    fonts::ensure_family(cx, &theme::get().font_family);
    host::probe_screen(cx);
    state().request_index_refresh();
    let for_launcher = shell.clone();
    if let Some(screen_h) = host::screen_height(cx) {
        theme::fit_window(screen_h, host::screen_width());
    }
    // Bare X11 cannot show the split window's unused part as nothing, so
    // the window is the panel itself there.
    let window_size = if host::opaque() {
        theme::get().frame_size()
    } else {
        size(px(theme::window_w()), px(theme::window_h()))
    };
    host::fitted(window_size);
    let bounds = host::bounds(window_size, cx);
    if let Some(kept) = cx.windows().first().copied().filter(|_| host::KEEP_WINDOW) {
        let reused = kept.update(cx, |_, window, cx| {
            window.replace_root(cx, |window, cx| Launcher::new(for_launcher, window, cx));
            host::reshow(window, bounds);
        });
        if reused.is_ok() {
            summoned(shell, cx);
        }
        return;
    }
    let result = cx.open_window(
        host::with_background(WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some("lookapp".into()),
            kind: host::kind(),
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            ..Default::default()
        }),
        move |window, cx| {
            host::decorate(window, bounds);
            cx.new(|cx| Launcher::new(for_launcher, window, cx))
        },
    );
    match result {
        Ok(_) => {
            WINDOW_OPENED.store(true, Ordering::Relaxed);
            summoned(shell, cx);
        }
        Err(err) if WINDOW_OPENED.load(Ordering::Relaxed) => {
            eprintln!("open window: {err:#}");
        }
        Err(err) => {
            // Without a window the shell is an invisible no-show, and a menu
            // launch has no terminal for the error, so say why and quit.
            let message = format!("Look could not open its window: {err:#}");
            eprintln!("{message}");
            crash::report_fatal(&message);
            linows_backend::connectors::stop();
            cx.quit();
        }
    }
}

fn summoned(shell: &Shell, cx: &mut App) {
    shell_visible(cx, true);
    // A command screen stays up until Esc leaves it, however long the
    // launcher was away; the query alone is subject to the retention
    // window.
    let expired = query_retention::query_clear_decision_after_show(true) != Some(false);
    let kept = std::mem::take(&mut *shell.retained.lock().unwrap_or_else(|p| p.into_inner()));
    let kept = std::cell::Cell::new(Some(if expired { kept.expire() } else { kept }));
    with_launcher(cx, |launcher, cx| {
        if let Some(kept) = kept.take() {
            launcher.restore(kept, cx);
        }
    });
}

/// What a kept window holds while hidden, so the launcher and its tasks go.
struct Parked;

impl gpui::Render for Parked {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::Empty
    }
}

pub(crate) fn hide(cx: &mut App) {
    let shell = cx.global::<Shell>().clone();
    for handle in cx.windows() {
        let _ = handle.update(cx, |view, window, cx| {
            if let Ok(launcher) = view.downcast::<Launcher>() {
                *shell.retained.lock().unwrap_or_else(|p| p.into_inner()) =
                    launcher.read(cx).retained(cx);
            }
            if host::KEEP_WINDOW {
                // The swap chain shows its last frame on the next summon, so
                // the empty one is presented before the window goes.
                window.replace_root(cx, |_, _| Parked);
                window.on_next_frame(|window, _| {
                    window.on_next_frame(|window, cx| {
                        if !shown(cx) {
                            host::conceal(window);
                        }
                    })
                });
            } else {
                window.remove_window();
            }
        });
    }
    query_retention::mark_hidden_now();
    bgimage::drop_base();
    shell_visible(cx, false);
    let executor = cx.background_executor().clone();
    executor
        .spawn({
            let executor = executor.clone();
            async move {
                executor.timer(TRIM_AFTER_HIDE).await;
                host::trim_heap();
            }
        })
        .detach();
}

pub(crate) fn show(cx: &mut App) {
    let shell = cx.global::<Shell>().clone();
    open(&shell, cx);
}

/// Up on screen. A window closed behind the shell's back (Alt+F4) counts as
/// down, so the next summon opens a new one.
fn shown(cx: &App) -> bool {
    cx.global::<Shell>().visible.load(Ordering::Relaxed) && !cx.windows().is_empty()
}

fn shell_visible(cx: &mut App, visible: bool) {
    cx.global::<Shell>()
        .visible
        .store(visible, Ordering::Relaxed);
}

impl gpui::Global for Shell {}

/// The launcher now up, if one is. A hide replaces it, so a handle taken
/// before one is stale.
pub(crate) fn launcher(cx: &App) -> Option<gpui::Entity<Launcher>> {
    cx.windows()
        .into_iter()
        .find_map(|handle| handle.downcast::<Launcher>()?.entity(cx).ok())
}

fn with_launcher(cx: &mut App, f: impl FnOnce(&mut Launcher, &mut gpui::Context<Launcher>)) {
    if let Some(launcher) = launcher(cx) {
        launcher.update(cx, f);
    }
}

/// Window pixels, pairwise, from "x y x y ...".
fn points(text: &str) -> Vec<Point<Pixels>> {
    let numbers: Vec<f32> = text
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    numbers
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[x, y]| point(px(*x), px(*y)))
        .collect()
}

/// Press at the first point, move through the rest, release at the last.
fn wheel(cx: &mut App, at: Point<Pixels>, lines: f32) {
    for handle in cx.windows() {
        let _ = handle.update(cx, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::ScrollWheel(ScrollWheelEvent {
                    position: at,
                    delta: ScrollDelta::Lines(point(0.0, -lines)),
                    modifiers: Modifiers::default(),
                    touch_phase: TouchPhase::Moved,
                }),
                cx,
            );
        });
    }
}

fn mouse(cx: &mut App, path: &[Point<Pixels>]) {
    let (Some(first), Some(last)) = (path.first(), path.last()) else {
        return;
    };
    for handle in cx.windows() {
        let _ = handle.update(cx, |_, window, cx| {
            let modifiers = Modifiers::default();
            let moved = |position, pressed_button| {
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button,
                    modifiers,
                })
            };
            window.dispatch_event(moved(*first, None), cx);
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: *first,
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
            for at in &path[1..] {
                window.dispatch_event(moved(*at, Some(MouseButton::Left)), cx);
            }
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: *last,
                    modifiers,
                    click_count: 1,
                }),
                cx,
            );
        });
    }
}

fn apply(command: Command, cx: &mut App) {
    match command {
        Command::Launch(text) => {
            let shell = cx.global::<Shell>().clone();
            if shown(cx) {
                hide(cx);
            }
            // Only the AI switch and the picks survive; the requested mode
            // replaces any kept query or command screen.
            {
                let mut retained = shell.retained.lock().unwrap_or_else(|p| p.into_inner());
                *retained = Retained {
                    ai_enabled: retained.ai_enabled,
                    picks: std::mem::take(&mut retained.picks),
                    ..Default::default()
                };
            }
            open(&shell, cx);
            with_launcher(cx, |launcher, cx| launcher.set_query(&text, cx));
        }
        Command::Query(text) => with_launcher(cx, |launcher, cx| launcher.set_query(&text, cx)),
        Command::Key(keystroke) => {
            with_launcher(cx, |launcher, cx| launcher.press_key(keystroke.clone(), cx))
        }
        Command::Click(at) => mouse(cx, &[at, at]),
        Command::Drag(from, to) => mouse(cx, &[from, to]),
        Command::Wheel(at, lines) => wheel(cx, at, lines),
        Command::Refresh => with_launcher(cx, |launcher, cx| launcher.refresh(cx)),
        // With a launcher it serialises the reload and the Extend tab
        // follows; without one, the engine alone, off the main loop.
        Command::ReloadSources => match launcher(cx) {
            Some(launcher) => launcher.update(cx, |launcher, cx| launcher.reload_sources(cx)),
            None => cx
                .background_executor()
                .spawn(async { blocks::reload_engine() })
                .detach(),
        },
        // Shown, not merely a window: Windows keeps a parked one while hidden.
        Command::ReloadConfig if shown(cx) => {
            with_launcher(cx, |launcher, cx| launcher.reload_config(cx))
        }
        // Hidden: no window to carry the banner; the theme and the bindings
        // load now for the next open, the engine off the UI thread. A kept
        // settings screen reads the file again rather than resume its copy.
        Command::ReloadConfig => {
            theme::load();
            bindings::load();
            if let Some(kept) = cx
                .global::<Shell>()
                .retained
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .settings
                .as_mut()
            {
                kept.forget_entries();
            }
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .spawn(async { blocks::reload_engine() })
                    .await;
                cx.update(|_| crate::hotkey::set_active(true));
            })
            .detach();
        }
        Command::Health(issues) => {
            with_launcher(cx, |launcher, cx| launcher.set_health(issues.clone(), cx))
        }
        #[cfg(target_os = "linux")]
        Command::OwnClipboard(forms, reply) => {
            let text = forms
                .into_iter()
                .find(|form| form.targets.contains(&TEXT_TARGET))
                .and_then(|form| String::from_utf8(form.payload).ok());
            let taken = match text {
                Some(text) => {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                    true
                }
                None => false,
            };
            let _ = reply.send(taken);
        }
        Command::Toggle if !shown(cx) => show(cx),
        Command::Toggle | Command::Hide => hide(cx),
        Command::Show => show(cx),
        Command::Quit => {
            // They lead their own session and would outlive the shell.
            linows_backend::connectors::stop();
            // The compositor keybinding this process registered goes with it.
            #[cfg(target_os = "linux")]
            if !probe_wanted() {
                linows_backend::platform::linux::wayland_shortcut::cleanup_keybinding();
            }
            cx.quit()
        }
    }
}

fn main() {
    host::tune_heap();
    host::attach_console();
    crash::install_panic_hook();

    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("lookapp {}", linows_backend::APP_VERSION);
        return;
    }

    let launch = engine_modes::parse_args(std::env::args().skip(1));
    match &launch {
        engine_modes::Launch::ListModes => {
            print!("{}", engine_modes::list_text());
            return;
        }
        engine_modes::Launch::UnknownMode(name) => {
            eprintln!(
                "lookapp: unknown mode \"{name}\"\n\n{}",
                engine_modes::list_text()
            );
            std::process::exit(2);
        }
        engine_modes::Launch::UnavailableMode(name) => {
            eprintln!("lookapp: mode \"{name}\" is not available on this platform");
            std::process::exit(2);
        }
        // A running launcher answers the same D-Bus call the hotkey makes;
        // with none running, this process becomes it.
        #[cfg(target_os = "linux")]
        engine_modes::Launch::Toggle
            if linows_backend::platform::linux::wayland_shortcut::request_toggle() =>
        {
            return;
        }
        _ => {}
    }
    // What a second launch hands the running one over the control socket.
    let summon = match &launch {
        engine_modes::Launch::ReloadConfig => engine_modes::RELOAD_CONFIG_COMMAND.to_owned(),
        engine_modes::Launch::Query { text } => format!("{LAUNCH_COMMAND}{text}"),
        _ => "toggle".to_owned(),
    };

    #[cfg(debug_assertions)]
    linows_backend::startup::setup_dev_env();
    // Before anything is written there: the socket, the databases, the clips.
    linows_backend::files::make_data_dir_private();
    linows_backend::startup::sync_integrations();

    let start_hidden = std::env::args().any(|a| a == linows_backend::autostart::HIDDEN_ARG);
    let (tx, rx) = async_channel::unbounded();
    let shell = Shell {
        tx,
        visible: Arc::new(AtomicBool::new(false)),
        retained: Arc::new(Mutex::new(Retained::default())),
    };
    linows_backend::host::install(Box::new(shell.clone()));
    // Before the index and the clipboard start: a second launch only hands
    // its summon over and exits.
    match serve_commands(shell.tx.clone(), &summon) {
        Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
            // The kind only: a launch's text is the user's own input.
            let kind = summon.split(' ').next().unwrap_or_default();
            eprintln!("lookapp: already running, sent {kind}");
            return;
        }
        Err(err) => eprintln!("control socket: {err}"),
        Ok(()) => {}
    }
    // A Look without a control socket (an older shell) still owns the bus
    // name: as on macOS, this process only toggles it and exits.
    #[cfg(target_os = "linux")]
    if !probe_wanted() && linows_backend::platform::linux::wayland_shortcut::service_owned() {
        if launch == engine_modes::Launch::ReloadConfig {
            eprintln!("lookapp: an older Look is running and cannot reload; restart it");
        } else {
            linows_backend::platform::linux::wayland_shortcut::request_toggle();
            eprintln!("lookapp: already running, toggled it");
        }
        return;
    }
    host::detach_console();
    state().start_bootstrap();
    // Off the startup path: it reads directories and spawns processes.
    std::thread::spawn(|| linows_backend::connectors::start(state()));
    if start_hidden {
        std::thread::spawn(launchpad::prime_controls);
    }
    linows_backend::sources_watch::start();
    // The histories `c"` and `ci"` list: loaded from disk now, then kept by
    // the poll thread.
    linows_backend::clipboard::start_monitor();
    #[cfg(target_os = "linux")]
    {
        linows_backend::platform::linux::prime_user_session();
        // A measurement instance (tools/pace.sh) runs beside the real one and
        // must not take its key or D-Bus name.
        if !probe_wanted() {
            let hotkey = shell.clone();
            let bind_key = linows_backend::hotkey::configured().enabled;
            linows_backend::platform::linux::wayland_shortcut::start(bind_key, move || {
                hotkey.send(Command::Toggle);
            });
        }
    }

    motion::set_desktop_reduces(linows_backend::platform::reduce_motion());
    // The one read until the user reloads.
    theme::load();
    gpui_platform::application()
        .with_assets(glyphs::Assets)
        .run(move |cx: &mut App| {
            // Hiding the launcher closes its only window; the process stays.
            cx.set_quit_mode(QuitMode::Explicit);
            cx.set_global(shell.clone());
            // Pins the X11 scale while gpui's screen size is still current.
            host::probe_screen(cx);
            cx.spawn(async move |cx| {
                while let Ok(command) = rx.recv().await {
                    cx.update(|cx| apply(command, cx));
                }
            })
            .detach();
            #[cfg(windows)]
            if !probe_wanted() {
                let (toggle, quit) = (shell.clone(), shell.clone());
                hotkey::start(
                    move || toggle.send(Command::Toggle),
                    move || quit.send(Command::Quit),
                );
            }
            if !start_hidden {
                match launch {
                    engine_modes::Launch::Query { text } => apply(Command::Launch(text), cx),
                    _ => open(&shell, cx),
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEV_COMMANDS: [&str; 5] = [
        "key enter",
        "query notes",
        "click 10 20",
        "drag 10 20 30 40",
        "wheel 10 20 3",
    ];

    #[test]
    fn product_commands_need_no_dev_gate() {
        for dev_allowed in [false, true] {
            let parse = |text| parse_command(text, dev_allowed);
            assert!(matches!(parse("toggle"), Some(Command::Toggle)));
            assert!(matches!(parse("show\n"), Some(Command::Show)));
            assert!(matches!(parse("hide"), Some(Command::Hide)));
            assert!(matches!(parse("quit"), Some(Command::Quit)));
            assert!(matches!(
                parse(engine_modes::RELOAD_CONFIG_COMMAND),
                Some(Command::ReloadConfig)
            ));
        }
    }

    #[test]
    fn launch_keeps_a_trailing_space() {
        for dev_allowed in [false, true] {
            let Some(Command::Launch(query)) = parse_command("launch :shell ", dev_allowed) else {
                panic!("launch not parsed");
            };
            assert_eq!(query, ":shell ");
        }
    }

    #[test]
    fn dev_commands_are_refused_without_the_gate() {
        for text in DEV_COMMANDS {
            assert!(parse_command(text, false).is_none(), "{text}");
        }
    }

    #[test]
    fn dev_commands_parse_behind_the_gate() {
        let parse = |text| parse_command(text, true);
        assert!(matches!(parse("key enter"), Some(Command::Key(_))));
        assert!(matches!(parse("query notes"), Some(Command::Query(q)) if q == "notes"));
        assert!(matches!(parse("click 10 20"), Some(Command::Click(_))));
        assert!(matches!(parse("drag 10 20 30 40"), Some(Command::Drag(..))));
        assert!(matches!(parse("wheel 10 20 3"), Some(Command::Wheel(..))));
        assert!(parse("click 10").is_none());
        assert!(parse("nonsense").is_none());
    }
}
