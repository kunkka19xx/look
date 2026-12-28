//! How a launcher message behaves, the same on every platform. The apps only
//! draw it.

const SUCCESS_SECONDS: f64 = 1.5;
const INFO_SECONDS: f64 = 2.0;
/// Long enough to read the message and reach one of its buttons.
const READ_SECONDS: f64 = 6.0;

/// The discriminants are what the FFI passes.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Success = 0,
    Info = 1,
    Warning = 2,
    Error = 3,
}

impl Tone {
    /// An unknown code is an error: the tone that stays up and can be copied.
    pub fn from_code(code: i32) -> Self {
        [Self::Success, Self::Info, Self::Warning]
            .into_iter()
            .find(|tone| *tone as i32 == code)
            .unwrap_or(Self::Error)
    }

    pub fn offers_copy(self) -> bool {
        matches!(self, Self::Warning | Self::Error)
    }

    /// How long a message stays up. `has_action` is a button besides Copy and
    /// Dismiss, such as Undo.
    pub fn seconds(self, has_action: bool) -> f64 {
        match self {
            _ if has_action || self.offers_copy() => READ_SECONDS,
            Self::Success => SUCCESS_SECONDS,
            _ => INFO_SECONDS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_with_a_button_stays_long_enough_to_press_it() {
        assert_eq!(Tone::Success.seconds(false), SUCCESS_SECONDS);
        assert_eq!(Tone::Success.seconds(true), READ_SECONDS);
        assert_eq!(Tone::Error.seconds(false), READ_SECONDS);
    }

    #[test]
    fn codes_round_trip() {
        for tone in [Tone::Success, Tone::Info, Tone::Warning, Tone::Error] {
            assert_eq!(Tone::from_code(tone as i32), tone);
        }
    }
}
