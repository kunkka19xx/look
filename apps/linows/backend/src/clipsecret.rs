//! Clips their owner asked history tools to leave alone. A password manager
//! puts a marker format beside the secret it copies; the monitor asks here
//! before it files a new clip. macOS reads the nspasteboard.org markers in
//! `ClipboardHistoryStore.swift`.

/// KeePassXC and KDE's own tools, on Wayland and X11.
const KDE_PASSWORD_HINT: &str = "x-kde-passwordManagerHint";
/// Windows: kept out of every clipboard monitor.
#[cfg(any(windows, test))]
const WIN_EXCLUDE_FROM_MONITORS: &str = "ExcludeClipboardContentFromMonitorProcessing";
/// Windows: the older convention, from clipboard viewers.
#[cfg(any(windows, test))]
const WIN_VIEWER_IGNORE: &str = "Clipboard Viewer Ignore";
/// Windows: a DWORD, where 0 keeps the clip out of the system's own history.
#[cfg(windows)]
const WIN_CAN_INCLUDE_IN_HISTORY: &str = "CanIncludeInClipboardHistory";

#[cfg(not(any(windows, test)))]
const MARKERS: [&str; 1] = [KDE_PASSWORD_HINT];
#[cfg(any(windows, test))]
const MARKERS: [&str; 3] = [
    KDE_PASSWORD_HINT,
    WIN_EXCLUDE_FROM_MONITORS,
    WIN_VIEWER_IGNORE,
];

/// Whether any of the formats a clip is offered in marks it as a secret.
fn marked<'a>(formats: impl IntoIterator<Item = &'a str>) -> bool {
    formats.into_iter().any(|format| MARKERS.contains(&format))
}

/// The value of `CanIncludeInClipboardHistory` that keeps a clip out.
#[cfg(any(windows, test))]
const WIN_HISTORY_DENIED: u32 = 0;

/// `CanIncludeInClipboardHistory`: absent or non-zero leaves the clip alone.
/// A value that was read decides. Offered but unreadable (another process
/// holds the clipboard) keeps the clip out: an owner that sets the format
/// almost always sets it to deny.
#[cfg(any(windows, test))]
fn history_denied(offered: bool, can_include: Option<u32>) -> bool {
    can_include.map_or(offered, |value| value == WIN_HISTORY_DENIED)
}

/// Whether what is on the clipboard now must stay out of the history. A
/// clipboard that will not list its formats counts as unmarked, so a session
/// without the means to ask keeps its history.
pub fn current_is_marked() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::formats().is_some_and(|formats| marked(formats.iter().map(String::as_str)))
    }

    #[cfg(windows)]
    {
        use crate::platform::windows::clipboard::{format_dword, format_offered};

        marked(MARKERS.into_iter().filter(|name| format_offered(name)))
            || history_denied(
                format_offered(WIN_CAN_INCLUDE_IN_HISTORY),
                format_dword(WIN_CAN_INCLUDE_IN_HISTORY),
            )
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    {
        false
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::time::{Duration, Instant};

    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, CreateWindowAux, WindowClass};

    /// Where the selection owner writes its answer on our window.
    const REPLY_PROPERTY: &[u8] = b"LOOK_CLIPBOARD_TARGETS";
    /// An owner that has not answered by now is not going to.
    const REPLY_TIMEOUT: Duration = Duration::from_millis(500);
    const REPLY_POLL: Duration = Duration::from_millis(5);
    /// In 32-bit units, far past any real list of targets.
    const MAX_TARGETS: u32 = 1024;

    /// Over data-control where the compositor has it, else from the X11
    /// selection: the same order arboard reads the text in, so the formats
    /// come from the clipboard the text did.
    pub fn formats() -> Option<Vec<String>> {
        wayland().or_else(x11)
    }

    fn wayland() -> Option<Vec<String>> {
        use wl_clipboard_rs::paste::{ClipboardType, Seat, get_mime_types};

        if !crate::platform::linux::transparency::is_wayland() {
            return None;
        }
        let types = get_mime_types(ClipboardType::Regular, Seat::Unspecified).ok()?;
        Some(types.into_iter().collect())
    }

    /// ICCCM: ask the CLIPBOARD owner to convert to TARGETS, then read the
    /// atoms it left on our window.
    fn x11() -> Option<Vec<String>> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let atom = |name: &[u8]| Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
        let clipboard = atom(b"CLIPBOARD")?;
        let targets = atom(b"TARGETS")?;
        let property = atom(REPLY_PROPERTY)?;

        // Never mapped, and gone with the connection.
        let window = conn.generate_id().ok()?;
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new(),
        )
        .ok()?;
        conn.convert_selection(window, clipboard, targets, property, x11rb::CURRENT_TIME)
            .ok()?;
        conn.flush().ok()?;

        let deadline = Instant::now() + REPLY_TIMEOUT;
        loop {
            match conn.poll_for_event().ok()? {
                Some(Event::SelectionNotify(notice)) if notice.requestor == window => {
                    if notice.property == x11rb::NONE {
                        return None;
                    }
                    break;
                }
                Some(_) => {}
                None if Instant::now() >= deadline => return None,
                None => std::thread::sleep(REPLY_POLL),
            }
        }

        let reply = conn
            .get_property(false, window, property, AtomEnum::ATOM, 0, MAX_TARGETS)
            .ok()?
            .reply()
            .ok()?;
        // Every request goes out before the first answer is read.
        let names: Vec<_> = reply
            .value32()?
            .filter_map(|target| conn.get_atom_name(target).ok())
            .collect();
        Some(
            names
                .into_iter()
                .filter_map(|cookie| String::from_utf8(cookie.reply().ok()?.name).ok())
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_copy_is_not_marked() {
        assert!(!marked([
            "text/plain",
            "text/plain;charset=utf-8",
            "UTF8_STRING"
        ]));
        assert!(!marked(["TARGETS", "TIMESTAMP", "STRING"]));
        assert!(!marked([]));
    }

    #[test]
    fn a_password_manager_copy_is_marked_on_each_platform() {
        assert!(marked(["text/plain", KDE_PASSWORD_HINT]));
        assert!(marked(["TARGETS", "UTF8_STRING", KDE_PASSWORD_HINT]));
        assert!(marked([WIN_EXCLUDE_FROM_MONITORS]));
        assert!(marked([WIN_VIEWER_IGNORE]));
    }

    #[test]
    fn only_a_zero_keeps_a_clip_out_of_the_windows_history() {
        assert!(history_denied(true, Some(0)));
        assert!(!history_denied(true, Some(1)));
        assert!(!history_denied(false, None));
    }

    #[test]
    fn an_unreadable_windows_history_flag_keeps_the_clip_out() {
        assert!(history_denied(true, None));
    }

    #[test]
    fn a_zero_that_was_read_keeps_the_clip_out_whatever_the_offer_said() {
        assert!(history_denied(false, Some(0)));
        assert!(!history_denied(false, Some(1)));
    }
}
