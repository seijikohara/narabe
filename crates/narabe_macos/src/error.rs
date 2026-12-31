//! The errors of this crate.

/// Explains why a function of macOS failed. The app shows the text without an
/// addition, so it starts with a capital letter.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The display is not connected any more.
    #[error("The display is not connected")]
    NotConnected,
    /// The display does not offer the mode any more.
    #[error("The display does not offer the size {0}")]
    NoMode(String),
    /// Only the main thread can read the displays, the shortcuts, and the keys.
    #[error("Only the main thread can read the displays, the shortcuts, and the keys")]
    WrongThread,
    /// macOS did not report the displays. This does not mean that no display is
    /// connected.
    #[error("macOS did not report the displays (error {0})")]
    Displays(i32),
    /// macOS rejected the arrangement.
    #[error("macOS did not accept the arrangement (error {0})")]
    Arrangement(i32),
    /// The display did not answer, or it answered with an error.
    #[error("The display did not accept the brightness")]
    Brightness,
    /// macOS did not report the shortcuts from the System Settings.
    #[error("macOS did not report its shortcuts (error {0})")]
    SystemShortcuts(i32),
    /// macOS did not start to report the pressed keys.
    #[error("macOS did not report the pressed keys")]
    KeyMonitor,
    /// The change of the login item failed.
    #[error("The login item did not change: {0}")]
    LoginItem(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_text_is_a_sentence() {
        for (error, text) in [
            (Error::NotConnected, "The display is not connected"),
            (
                Error::NoMode("1920 × 1080".to_owned()),
                "The display does not offer the size 1920 × 1080",
            ),
            (
                Error::Arrangement(1_001),
                "macOS did not accept the arrangement (error 1001)",
            ),
            (
                Error::Brightness,
                "The display did not accept the brightness",
            ),
            (
                Error::LoginItem("Denied".to_owned()),
                "The login item did not change: Denied",
            ),
        ] {
            assert_eq!(error.to_string(), text);
        }
    }
}
