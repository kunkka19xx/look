//! Shared WinRT `Windows.Devices.Radios.Radio` plumbing for the Wi-Fi and
//! Bluetooth toggles: lookup, access request, and the settle-poll after a set.
//! Each control describes its radio with a [`RadioSwitch`].

use crate::platform::windows::ensure_mta;
use crate::qactions::{ActionIntent, ActionOutcome, ActionState};
use std::thread;
use std::time::{Duration, Instant};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};

const SETTLE_TIMEOUT: Duration = Duration::from_millis(1500);
const POLL_INTERVAL: Duration = Duration::from_millis(80);

/// Windows did not answer, which says nothing about the radio being off.
const UNREADABLE: &str = "Windows could not read the radio state";

/// One kind of radio as an on/off control, with the wording its tile uses.
pub struct RadioSwitch {
    pub kind: RadioKind,
    /// As banners name it, e.g. "Wi-Fi".
    pub name: &'static str,
    /// Shown when the machine has no such radio.
    pub missing: &'static str,
}

impl RadioSwitch {
    /// The display state. A failed read is unavailable, never off.
    pub fn state(&self) -> ActionState {
        let power = of_kind(self.kind, self.missing).and_then(|r| power(&r).ok_or(UNREADABLE));
        match power {
            Ok(true) => ActionState::On,
            Ok(false) => ActionState::Off,
            Err(reason) => ActionState::Unavailable {
                reason: reason.to_string(),
            },
        }
    }

    pub fn apply(&self, intent: ActionIntent) -> ActionOutcome {
        match self.switch(intent) {
            Ok(banner) => ActionOutcome::Ok {
                banner: Some(banner),
            },
            Err(message) => ActionOutcome::Failed { message },
        }
    }

    /// Drives the radio and waits for it to settle. The banner, or why not.
    fn switch(&self, intent: ActionIntent) -> Result<String, String> {
        let name = self.name;
        let radio = of_kind(self.kind, self.missing)?;
        let target = match intent {
            ActionIntent::Toggle => !is_on(&radio),
            ActionIntent::SetOn(on) => on,
            ActionIntent::Run => return Err(format!("{name} has no run action")),
        };
        let failed = || format!("Could not turn {name} {}", on_off(target));
        set_powered(&radio, target).map_err(|err| match err {
            RadioError::Denied => format!("{name} access is blocked by Windows"),
            RadioError::Failed => failed(),
        })?;
        if !wait_for(&radio, target) {
            return Err(failed());
        }
        Ok(format!("{name} {}", on_off(target)))
    }
}

/// Why a power change didn't take: access blocked, or the set itself failed.
enum RadioError {
    Denied,
    Failed,
}

/// The first radio of `kind`. The error is the reason to show: `missing` when
/// the machine has none, [`UNREADABLE`] when the lookup itself failed.
fn of_kind(kind: RadioKind, missing: &'static str) -> Result<Radio, &'static str> {
    ensure_mta();
    let radios = Radio::GetRadiosAsync()
        .and_then(|op| op.join())
        .map_err(|err| {
            eprintln!("look: radio lookup failed: {err}");
            UNREADABLE
        })?;
    radios
        .into_iter()
        .find(|r| r.Kind() == Ok(kind))
        .ok_or(missing)
}

/// Whether the radio is on, or `None` when Windows does not say.
fn power(radio: &Radio) -> Option<bool> {
    match radio.State() {
        Ok(RadioState::On) => Some(true),
        Ok(RadioState::Off | RadioState::Disabled) => Some(false),
        other => {
            eprintln!("look: radio state not known: {other:?}");
            None
        }
    }
}

fn is_on(radio: &Radio) -> bool {
    power(radio) == Some(true)
}

/// Request access, then drive the radio to `on`.
fn set_powered(radio: &Radio, on: bool) -> Result<(), RadioError> {
    let access = Radio::RequestAccessAsync()
        .and_then(|op| op.join())
        .map_err(|_| RadioError::Denied)?;
    if access != RadioAccessStatus::Allowed {
        return Err(RadioError::Denied);
    }
    let target = if on { RadioState::On } else { RadioState::Off };
    match radio.SetStateAsync(target).and_then(|op| op.join()) {
        Ok(RadioAccessStatus::Allowed) => Ok(()),
        Ok(_) => Err(RadioError::Denied),
        Err(_) => Err(RadioError::Failed),
    }
}

/// Poll until the radio reports `target` or the settle timeout elapses.
fn wait_for(radio: &Radio, target: bool) -> bool {
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    loop {
        if power(radio) == Some(target) {
            return true;
        }
        if Instant::now() >= deadline {
            return power(radio) == Some(target);
        }
        thread::sleep(POLL_INTERVAL);
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}
