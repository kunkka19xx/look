//! Linux host: a centred layer shell surface on Wayland (a plain toplevel where
//! the compositor has none, as on GNOME), a borderless floating dialog on
//! X11, commands over a Unix socket.

use std::io::Write;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use gpui::{
    App, Bounds, LinuxWindowBackground, Pixels, Size, Window, WindowKind, WindowOptions,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    point, px,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use linows_backend::platform::linux::{outputs, wm};

/// Blur behind comes from the compositor over its own protocol, see blur/wayland.rs.
pub fn with_background(options: WindowOptions) -> WindowOptions {
    WindowOptions {
        linux_window_background: LinuxWindowBackground::Transparent,
        ..options
    }
}

/// A hide drops the surface; a layer surface cannot be unmapped and kept.
pub const KEEP_WINDOW: bool = false;

pub fn conceal(_: &Window) {}

pub fn reshow(_: &Window, _: Bounds<Pixels>) {}

const SOCKET_NAME: &str = "lookapp.sock";
/// A second instance beside the real one (tools/pace.sh) answers on its own
/// socket so the two do not trade commands.
const SOCKET_ENV: &str = "LOOK_CONTROL_SOCKET";

/// `printf toggle | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/lookapp.sock`.
/// A launcher already answering gets `summon` instead, and the caller exits.
pub fn bind(summon: &str) -> std::io::Result<UnixListener> {
    let path = std::env::var_os(SOCKET_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join(SOCKET_NAME)
        });
    if let Ok(mut running) = UnixStream::connect(&path) {
        let _ = running.write_all(summon.as_bytes());
        return Err(std::io::ErrorKind::AddrInUse.into());
    }
    let _ = std::fs::remove_file(&path);
    UnixListener::bind(&path)
}

/// gpui's own pick between its two Linux backends (`guess_compositor`).
fn is_x11() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_none_or(|d| d.is_empty())
}

/// The window is a layer surface, which outranks every toplevel: a dialog
/// can only come up behind it.
pub fn layered() -> bool {
    !is_x11() && wm::has_layer_shell()
}

static OPAQUE: AtomicBool = AtomicBool::new(false);

/// The monitor the launcher opens on. gpui's X11 display is the whole root
/// window, which spans every monitor; centring on it lands on the seam
/// between two of them. Kept for the summon, so a layout switch (`fit`)
/// recentres on the same monitor even if the pointer has moved since.
static MONITOR: Mutex<Option<Bounds<Pixels>>> = Mutex::new(None);

/// Asked again on every summon, since a compositor may have started and the
/// pointer may be on another monitor. Bare X11 has nothing to blend a
/// transparent pixel with, so the gaps between the cards come out black.
pub fn probe_screen(cx: &App) {
    let conn = is_x11().then(|| x11rb::connect(None).ok()).flatten();
    let composited = conn.as_ref().is_some_and(|(c, n)| x11_composited(c, *n));
    OPAQUE.store(is_x11() && !composited, Ordering::Relaxed);
    let root = cx.primary_display().map(|d| d.bounds());
    let picked = conn
        .zip(root)
        .and_then(|((c, n), root)| x11_active_monitor(&c, n, root));
    *MONITOR.lock().unwrap_or_else(|p| p.into_inner()) = picked;
}

fn monitor() -> Option<Bounds<Pixels>> {
    *MONITOR.lock().unwrap_or_else(|p| p.into_inner())
}

/// Whether the root must paint a solid backdrop, as of the last summon.
pub fn opaque() -> bool {
    OPAQUE.load(Ordering::Relaxed)
}

/// A compositing manager owns `_NET_WM_CM_S<screen>` (EWMH).
fn x11_composited(conn: &impl x11rb::connection::Connection, screen: usize) -> bool {
    use x11rb::protocol::xproto::ConnectionExt;

    let name = format!("_NET_WM_CM_S{screen}");
    let owner = conn
        .intern_atom(false, name.as_bytes())
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|atom| conn.get_selection_owner(atom.atom).ok())
        .and_then(|c| c.reply().ok());
    let _ = conn.flush();
    owner.is_some_and(|o| o.owner != x11rb::NONE)
}

/// Hand freed heap pages back to the kernel. glibc keeps a malloc arena per
/// thread and returns little on its own, so a hidden launcher would sit on
/// the peak of every summon before it.
pub fn trim_heap() {
    #[cfg(target_env = "gnu")]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> std::ffi::c_int;
        }
        // SAFETY: plain glibc call with no pointers; safe from any thread.
        unsafe { malloc_trim(0) };
    }
}

/// A terminal is always the parent's to begin with.
pub fn attach_console() {}

pub fn detach_console() {}

/// Caps glibc at two arenas and sends allocations over 1 MB straight to mmap,
/// so a decoded screenshot or icon batch goes back to the kernel when freed
/// instead of staying in a per-thread arena. Call before any thread starts.
pub fn tune_heap() {
    #[cfg(target_env = "gnu")]
    {
        const M_MMAP_THRESHOLD: std::ffi::c_int = -3;
        const M_ARENA_MAX: std::ffi::c_int = -8;
        unsafe extern "C" {
            fn mallopt(param: std::ffi::c_int, value: std::ffi::c_int) -> std::ffi::c_int;
        }
        // SAFETY: plain glibc calls with no pointers, made before other threads.
        unsafe {
            mallopt(M_MMAP_THRESHOLD, 1024 * 1024);
            mallopt(M_ARENA_MAX, 2);
        }
    }
}

/// Logical height of the screen the launcher opens on: the picked monitor on
/// X11, then xdg-output, since gpui has no primary display on Wayland and
/// rounds fractional scales.
pub fn screen_height(cx: &App) -> Option<f32> {
    monitor()
        .map(|m| f32::from(m.size.height))
        .or_else(|| outputs::logical_height().map(|h| h as f32))
        .or_else(|| {
            cx.primary_display()
                .or_else(|| cx.displays().into_iter().next())
                .map(|d| f32::from(d.bounds().size.height))
        })
}

/// Logical width of the picked monitor on X11, which the window must fit in.
pub fn screen_width() -> Option<f32> {
    monitor().map(|m| f32::from(m.size.width))
}

/// Wayland: no anchor, so the compositor centres it, as the GTK port does.
/// X11: centred on the picked monitor, top aligned with the split panel's;
/// placed again by `decorate`.
pub fn bounds(size: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    let origin = match cx.primary_display().filter(|_| is_x11()) {
        Some(display) => {
            let screen = monitor().unwrap_or_else(|| display.bounds());
            let split_h = px(crate::theme::window_h());
            point(
                (screen.origin.x + (screen.size.width - size.width) / 2.0).round(),
                (screen.origin.y + (screen.size.height - split_h) / 2.0).round(),
            )
        }
        None => point(px(0.0), px(0.0)),
    };
    Bounds { origin, size }
}

/// gpui's logical-per-physical factor, taken from the first probe: its root
/// size is fixed at connect, so a later RandR change would skew a fresh ratio.
static X11_SCALE: OnceLock<f32> = OnceLock::new();

/// The RandR monitor under the pointer, else the primary one, else the
/// first, in the logical units of `root` (gpui's whole-screen display).
fn x11_active_monitor(
    conn: &impl x11rb::connection::Connection,
    screen_num: usize,
    root: Bounds<Pixels>,
) -> Option<Bounds<Pixels>> {
    use x11rb::protocol::randr::{ConnectionExt as _, MonitorInfo};
    use x11rb::protocol::xproto::ConnectionExt as _;

    let screen = conn.setup().roots.get(screen_num)?;
    if screen.width_in_pixels == 0 {
        return None;
    }
    let to_logical =
        *X11_SCALE.get_or_init(|| f32::from(root.size.width) / f32::from(screen.width_in_pixels));
    let monitors = conn
        .randr_get_monitors(screen.root, true)
        .ok()?
        .reply()
        .ok()?
        .monitors;
    let pointer = conn
        .query_pointer(screen.root)
        .ok()
        .and_then(|c| c.reply().ok())
        .filter(|p| p.same_screen);
    let contains = |m: &MonitorInfo, x: i16, y: i16| {
        let (x, y) = (i32::from(x), i32::from(y));
        x >= i32::from(m.x)
            && y >= i32::from(m.y)
            && x < i32::from(m.x) + i32::from(m.width)
            && y < i32::from(m.y) + i32::from(m.height)
    };
    let pick = pointer
        .and_then(|p| monitors.iter().find(|m| contains(m, p.root_x, p.root_y)))
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or_else(|| monitors.first())?;
    Some(Bounds {
        origin: point(
            px(f32::from(pick.x) * to_logical),
            px(f32::from(pick.y) * to_logical),
        ),
        size: Size {
            width: px(f32::from(pick.width) * to_logical),
            height: px(f32::from(pick.height) * to_logical),
        },
    })
}

/// The size last asked of X, so each frame does not ask again.
static FITTED: Mutex<Option<Size<Pixels>>> = Mutex::new(None);

pub fn fitted(size: Size<Pixels>) {
    *FITTED.lock().unwrap_or_else(|p| p.into_inner()) = Some(size);
}

/// Bare X11: resize and recentre the window on a layout switch.
pub fn fit(window: &mut Window, frame: Size<Pixels>, cx: &App) {
    use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt};

    if !opaque() {
        return;
    }
    {
        let mut last = FITTED.lock().unwrap_or_else(|p| p.into_inner());
        if *last == Some(frame) {
            return;
        }
        *last = Some(frame);
    }
    let (Some(wid), Ok((conn, _))) = (x11_window(window), x11rb::connect(None)) else {
        window.resize(frame);
        return;
    };
    let target = bounds(frame, cx);
    let scale = window.scale_factor();
    let device = |v: Pixels| (f32::from(v) * scale).round();
    let aux = ConfigureWindowAux::new()
        .x(device(target.origin.x) as i32)
        .y(device(target.origin.y) as i32)
        .width(device(frame.width) as u32)
        .height(device(frame.height) as u32);
    let _ = conn.configure_window(wid, &aux);
    x11_sync(&conn);
}

/// Round trip so the server applies requests before the connection drops.
fn x11_sync(conn: &impl x11rb::protocol::xproto::ConnectionExt) {
    let _ = conn.get_input_focus().map(|c| c.reply());
}

/// X11, after gpui has asked for the map: drop the frame gpui requested and
/// move the window where `bounds` says, since a tiling WM (i3) places a window
/// itself on map and only takes a position from a mapped one. Then ask for
/// focus.
///
/// gpui writes its own `_MOTIF_WM_HINTS` (a frame) on its connection, which
/// may not be flushed yet, so the fix-up waits off thread for the map.
pub fn decorate(window: &Window, bounds: Bounds<Pixels>) {
    if !is_x11() {
        return;
    }
    if let Some(wid) = x11_window(window) {
        let scale = window.scale_factor();
        let x = (f32::from(bounds.origin.x) * scale).round() as i32;
        let y = (f32::from(bounds.origin.y) * scale).round() as i32;
        std::thread::spawn(move || x11_undecorate_and_place(wid, x, y));
    }
    window.activate();
}

fn x11_window(window: &Window) -> Option<u32> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
        _ => None,
    }
}

/// Once the window is viewable: `_MOTIF_WM_HINTS` with only the decorations
/// flag set and no decorations, which i3 reads as `border none`; then a
/// ConfigureWindow for the origin. On i3 the border is also set over its IPC,
/// which does not depend on when it reads the hints.
fn x11_undecorate_and_place(wid: u32, x: i32, y: i32) {
    use std::time::{Duration, Instant};
    use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt, MapState, PropMode};
    use x11rb::wrapper::ConnectionExt as _;

    const MAP_WAIT: Duration = Duration::from_millis(500);
    const MAP_POLL: Duration = Duration::from_millis(5);

    let Ok((conn, _)) = x11rb::connect(None) else {
        return;
    };
    let started = Instant::now();
    loop {
        let viewable = conn
            .get_window_attributes(wid)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|a| a.map_state == MapState::VIEWABLE);
        match viewable {
            Some(true) => break,
            // Gone already: hidden before the WM got to it.
            None => return,
            Some(false) if started.elapsed() > MAP_WAIT => break,
            Some(false) => std::thread::sleep(MAP_POLL),
        }
    }
    let motif = conn
        .intern_atom(false, b"_MOTIF_WM_HINTS")
        .ok()
        .and_then(|c| c.reply().ok());
    if let Some(motif) = motif {
        let _ = conn.change_property32(
            PropMode::REPLACE,
            wid,
            motif.atom,
            motif.atom,
            &[1 << 1, 0, 0, 0, 0],
        );
    }
    let _ = conn.configure_window(wid, &ConfigureWindowAux::new().x(x).y(y));
    x11_sync(&conn);
    if std::env::var_os("I3SOCK").is_some() {
        let _ = std::process::Command::new("i3-msg")
            .arg(format!("[id={wid}] border none"))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// On X11 a layer shell kind falls back to a normal toplevel, which a tiling
/// WM such as i3 tiles. A dialog stays managed (focus, stacking) but floats:
/// the role min == max size hints play, which gpui does not let a caller
/// set.
///
/// Mutter has no layer shell, and gpui fails the open rather than fall back,
/// so a normal toplevel stands in; GNOME places it.
pub fn kind() -> WindowKind {
    if is_x11() {
        return WindowKind::Dialog;
    }
    if !layered() {
        return WindowKind::Normal;
    }
    WindowKind::LayerShell(LayerShellOptions {
        namespace: "lookapp".into(),
        layer: Layer::Overlay,
        anchor: Anchor::empty(),
        // sway hands an on-demand surface the keyboard on map and takes it
        // back in the same batch, so the window never counts as active, runs
        // at the inactive frame rate and gets no keys. niri keeps on-demand
        // focus, and it is the mode that lets other surfaces take the keyboard.
        keyboard_interactivity: if wm::is_sway() {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::OnDemand
        },
        ..Default::default()
    })
}
