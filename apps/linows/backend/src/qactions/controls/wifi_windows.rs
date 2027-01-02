//! Windows Wi-Fi radio toggle. Action id: `"wifi"`. Windows peer of `wifi.rs`;
//! the WinRT radio plumbing is shared with Bluetooth in `radio_windows`.

use super::radio_windows::RadioSwitch;
use crate::qactions::{ActionIntent, ActionOutcome, ActionState, SystemControl};
use windows::Devices::Radios::RadioKind;

const RADIO: RadioSwitch = RadioSwitch {
    kind: RadioKind::WiFi,
    name: "Wi-Fi",
    missing: "No Wi-Fi hardware",
};

pub struct WifiControl;

impl SystemControl for WifiControl {
    fn state(&self) -> ActionState {
        RADIO.state()
    }

    fn apply(&self, intent: ActionIntent) -> ActionOutcome {
        RADIO.apply(intent)
    }
}
