//! Win32 host: a topmost tool popup centred on the primary monitor.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use gpui::{App, Bounds, Pixels, Size, Window, WindowKind, WindowOptions, WindowsWindowBackground};
use linows_backend::platform::windows::window_focus::bring_to_front;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HANDLE, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, FreeConsole, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE,
    STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClientRect, HWND_TOPMOST, SW_HIDE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_CLIPSIBLINGS,
    WS_POPUP, WS_VISIBLE,
};

/// Per-pixel alpha, so the cards' rounded edges stay anti-aliased.
pub fn with_background(options: WindowOptions) -> WindowOptions {
    WindowOptions {
        windows_window_background: WindowsWindowBackground::Transparent,
        ..options
    }
}

/// A hide keeps the window and its swap chain: each new one costs ~100 MB that
/// the D3D runtime keeps after the close, worst under software rendering.
pub const KEEP_WINDOW: bool = true;

pub fn conceal(window: &Window) {
    if let Some(hwnd) = hwnd(window) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

/// The kept window back at `bounds`, on top and with the keyboard.
pub fn reshow(window: &Window, bounds: Bounds<Pixels>) {
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    let scale = window.scale_factor();
    let px = |v: Pixels| (f32::from(v) * scale).round() as i32;
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            px(bounds.origin.x),
            px(bounds.origin.y),
            px(bounds.size.width),
            px(bounds.size.height),
            SWP_SHOWWINDOW,
        );
    }
    bring_to_front(hwnd.0 as isize);
    note_raise();
}

/// Logical height of the primary monitor, which the popup centres on.
pub fn screen_height(cx: &App) -> Option<f32> {
    cx.primary_display()
        .map(|d| f32::from(d.bounds().size.height))
}

pub fn screen_width() -> Option<f32> {
    None
}

pub fn bounds(size: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    Bounds::centered(None, size, cx)
}

/// The frame sits inside the split window; nothing to fit.
pub fn fitted(_: Size<Pixels>) {}

pub fn fit(_: &mut Window, _: Size<Pixels>, _: &App) {}

/// DWM always composites, and `bounds` centres on the primary monitor.
pub fn probe_screen(_: &App) {}

/// The Windows heap decommits on its own.
pub fn trim_heap() {}

pub fn tune_heap() {}

const STD_HANDLES: [STD_HANDLE; 3] = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];

/// Bit `i` set when `STD_HANDLES[i]` came from the parent's console.
static BORROWED: AtomicU8 = AtomicU8::new(0);

fn std_handle(which: STD_HANDLE) -> Option<HANDLE> {
    // SAFETY: plain Win32 call with no pointers.
    unsafe { GetStdHandle(which) }
        .ok()
        .filter(|h| !h.is_invalid())
}

/// Without a console `--version` from cmd or PowerShell prints nothing, so
/// borrow the parent's. A redirected stdout already has its pipe and is left
/// alone.
pub fn attach_console() {
    if std_handle(STD_OUTPUT_HANDLE).is_some() {
        return;
    }
    let before = STD_HANDLES.map(std_handle);
    // SAFETY: plain Win32 calls with no pointers, made before any output.
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            return;
        }
        let mut borrowed = 0u8;
        for (i, (which, kept)) in STD_HANDLES.into_iter().zip(before).enumerate() {
            match kept {
                Some(handle) => {
                    let _ = SetStdHandle(which, handle);
                }
                None => borrowed |= 1u8 << i,
            }
        }
        BORROWED.store(borrowed, Ordering::Relaxed);
    }
}

/// Closing the terminal would otherwise take the launcher with it.
pub fn detach_console() {
    let borrowed = BORROWED.swap(0, Ordering::Relaxed);
    if borrowed == 0 {
        return;
    }
    // SAFETY: plain Win32 calls with no pointers.
    unsafe {
        let _ = FreeConsole();
        for (i, which) in STD_HANDLES.into_iter().enumerate() {
            if borrowed & (1u8 << i) != 0 {
                let _ = SetStdHandle(which, HANDLE::default());
            }
        }
    }
}

pub fn opaque() -> bool {
    false
}

pub fn kind() -> WindowKind {
    WindowKind::PopUp
}

pub fn hwnd(window: &Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(HWND(handle.hwnd.get() as _))
}

/// gpui creates the popup with style 0, which Windows turns into a captioned
/// overlapped window: DWM then paints frame, shadow and theme backdrop behind
/// the transparent pixels. A bare WS_POPUP gets none of that; the window
/// shrinks to its old client rect so the content does not move. Then it takes
/// the foreground from whichever app the hotkey was pressed in.
pub fn decorate(window: &Window, _: Bounds<Pixels>) {
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    unsafe {
        let mut client = RECT::default();
        let mut origin = POINT::default();
        if GetClientRect(hwnd, &mut client).is_err() || !ClientToScreen(hwnd, &mut origin).as_bool()
        {
            return;
        }
        SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            (WS_POPUP | WS_VISIBLE | WS_CLIPSIBLINGS).0 as isize,
        );
        let _ = SetWindowPos(
            hwnd,
            None,
            origin.x,
            origin.y,
            client.right,
            client.bottom,
            SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    bring_to_front(hwnd.0 as isize);
    note_raise();
}

/// Who currently owns the foreground window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Foreground {
    /// This process: the launcher, or a dialog it opened (the folder picker).
    Ours,
    /// Another process.
    Other,
    /// No foreground window right now (mid-switch).
    Unknown,
}

/// Whether the last raise left the launcher in the foreground, recorded at
/// the raise itself: the blur poll runs a tick later, and a switch away in
/// between would otherwise look like the launcher never had the foreground.
static RAISED: AtomicBool = AtomicBool::new(false);

fn note_raise() {
    RAISED.store(foreground() == Foreground::Ours, Ordering::Relaxed);
}

/// Whether a raise put the launcher in the foreground since the last call.
pub fn take_raised() -> bool {
    RAISED.swap(false, Ordering::Relaxed)
}

/// Who owns the foreground window: this process (the launcher, or a dialog it
/// opened such as the folder picker), another process, or nobody mid-switch.
pub fn foreground() -> Foreground {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0u32;
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return Foreground::Unknown;
        }
        GetWindowThreadProcessId(fg, Some(&mut pid));
    }
    if pid == std::process::id() {
        Foreground::Ours
    } else {
        Foreground::Other
    }
}
