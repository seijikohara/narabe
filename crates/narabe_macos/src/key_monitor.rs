//! The keys that the user presses while the app records a shortcut.

use std::{
    fmt,
    ptr::{self, NonNull},
};

use block2::RcBlock;
use objc2::{MainThreadMarker, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags};

use crate::{Error, Shortcut};

/// The key codes of macOS for the keys that end a recording.
const KEY_ESCAPE: u16 = 53;
const KEY_DELETE: u16 = 51;
const KEY_FORWARD_DELETE: u16 = 117;

/// The meaning of a key for the recording of a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPress {
    /// The user cancels the recording with the Esc key.
    Cancel,
    /// The user removes the shortcut with a Delete key.
    Remove,
    /// The user pressed a complete shortcut.
    Shortcut(Shortcut),
    /// The keys are not a shortcut. The user can have pressed only a part of it.
    Other,
}

impl KeyPress {
    fn new(key_code: u16, flags: NSEventModifierFlags) -> Self {
        let modifiers = NSEventModifierFlags::Control
            | NSEventModifierFlags::Option
            | NSEventModifierFlags::Shift
            | NSEventModifierFlags::Command;
        match (key_code, flags.intersects(modifiers)) {
            (KEY_ESCAPE, false) => Self::Cancel,
            (KEY_DELETE | KEY_FORWARD_DELETE, false) => Self::Remove,
            _ => Shortcut::new(key_code, flags).map_or(Self::Other, Self::Shortcut),
        }
    }
}

/// Receives each key that the user presses in the app. The menus and the windows of
/// the app do not get the keys.
///
/// The app works normally again after the drop of the monitor.
pub struct KeyMonitor {
    monitor: Retained<AnyObject>,
}

impl KeyMonitor {
    /// Starts to receive the keys. macOS calls `on_press` on the main thread.
    ///
    /// Do not drop the value in `on_press`, because macOS uses the function then.
    ///
    /// # Errors
    ///
    /// Returns an error if the thread is not the main thread, or if macOS adds no
    /// monitor.
    pub fn new(on_press: impl Fn(KeyPress) + 'static) -> Result<Self, Error> {
        MainThreadMarker::new().ok_or(Error::WrongThread)?;
        let block = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: AppKit passes a valid event for the time of the call.
            let event = unsafe { event.as_ref() };
            on_press(KeyPress::new(event.keyCode(), event.modifierFlags()));
            // Without an event, AppKit continues with nothing.
            ptr::null_mut()
        });
        // SAFETY: The block returns null, which AppKit permits.
        let monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block)
        };
        let monitor = monitor.ok_or(Error::KeyMonitor)?;
        Ok(Self { monitor })
    }
}

impl Drop for KeyMonitor {
    fn drop(&mut self) {
        // SAFETY: The object comes from the function that adds a monitor.
        unsafe { NSEvent::removeMonitor(&self.monitor) };
    }
}

impl fmt::Debug for KeyMonitor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("KeyMonitor").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_has_one_meaning_for_the_recording() {
        const KEY_Q: u16 = 12;
        const KEY_TAB: u16 = 48;
        let none = NSEventModifierFlags::empty();
        let command = NSEventModifierFlags::Command;
        let caps_lock = NSEventModifierFlags::CapsLock;
        let shortcut = KeyPress::Shortcut("⌘Q".parse().unwrap());
        for (key_code, flags, press) in [
            (KEY_Q, command, shortcut),
            (KEY_Q, none, KeyPress::Other),
            (KEY_ESCAPE, none, KeyPress::Cancel),
            (KEY_ESCAPE, caps_lock, KeyPress::Cancel),
            (KEY_ESCAPE, command, KeyPress::Other),
            (KEY_DELETE, none, KeyPress::Remove),
            (KEY_FORWARD_DELETE, none, KeyPress::Remove),
            (KEY_DELETE, command, KeyPress::Other),
            (KEY_TAB, none, KeyPress::Other),
        ] {
            assert_eq!(KeyPress::new(key_code, flags), press, "{key_code}");
        }
    }

    #[test]
    fn only_the_main_thread_records_keys() {
        // A test does not run on the main thread.
        let monitor = KeyMonitor::new(|_| ());
        assert_eq!(monitor.err(), Some(Error::WrongThread));
    }
}
