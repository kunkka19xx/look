use std::marker::PhantomData;
use std::sync::Once;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoIncrementMTAUsage, CoInitializeEx, CoUninitialize,
};

/// Keep the process in an MTA so WinRT/COM calls on pooled blocking threads work:
/// a thread that never called `CoInitializeEx` joins the implicit MTA.
pub fn ensure_mta() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

/// A single-threaded apartment for shell COM calls, left again on drop.
///
/// Background work runs on the Windows thread pool, which WinRT shares. A pool
/// thread left in an STA fails the WinRT call that lands on it next with
/// `RPC_E_CHANGED_MODE`. Declare it before any COM object, so it drops last.
pub struct StaScope {
    entered: bool,
    /// The apartment belongs to this thread.
    _not_send: PhantomData<*const ()>,
}

impl StaScope {
    pub fn enter() -> Self {
        // Fails when the thread already has another apartment model. The shell
        // calls work there too, and a failed call must not be balanced.
        let entered = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        Self {
            entered,
            _not_send: PhantomData,
        }
    }
}

impl Drop for StaScope {
    fn drop(&mut self) {
        if self.entered {
            unsafe { CoUninitialize() };
        }
    }
}

pub mod autostart;
pub mod clipboard;
pub mod drives;
pub mod fonts;
pub mod icons;
pub mod install_path;
pub mod keysynth;
pub mod known_folders;
pub mod launch;
pub mod path_env;
pub mod process;
pub mod recycle_bin;
pub mod registry;
mod shortcut;
pub mod sysinfo;
pub mod tools;
pub mod update;
pub mod version;
pub mod window_focus;

#[cfg(test)]
mod tests {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

    /// A pool thread that resolved an icon has to take WinRT work afterwards.
    #[test]
    fn resolving_an_icon_leaves_the_thread_without_an_apartment() {
        std::thread::spawn(|| {
            let windir = std::env::var("WINDIR").expect("WINDIR is set");
            assert!(super::icons::resolve("app", &format!("{windir}/explorer.exe")).is_some());
            let mta = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            assert!(mta.is_ok(), "the thread kept its apartment: {mta:?}");
            unsafe { CoUninitialize() };
        })
        .join()
        .expect("the icon thread");
    }
}
