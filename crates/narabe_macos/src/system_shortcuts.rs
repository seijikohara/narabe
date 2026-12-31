//! The shortcuts of macOS that the user can change in the System Settings.

use std::ptr::NonNull;

use objc2::MainThreadMarker;
use objc2_app_kit::NSEventModifierFlags;
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType,
};

use crate::{Error, Shortcut};

/// A list from Carbon. Each entry describes one shortcut.
type List = CFArray<CFDictionary<CFString, CFType>>;

// The keys of an entry, from `CarbonEvents.h`.
const KEY_CODE: &str = "kHISymbolicHotKeyCode";
const MODIFIERS: &str = "kHISymbolicHotKeyModifiers";
const IS_ENABLED: &str = "kHISymbolicHotKeyEnabled";

/// The bits of the modifier keys in Carbon, from `Events.h`.
const CARBON_MODIFIERS: [(i64, NSEventModifierFlags); 4] = [
    (0x0100, NSEventModifierFlags::Command),
    (0x0200, NSEventModifierFlags::Shift),
    (0x0800, NSEventModifierFlags::Option),
    (0x1000, NSEventModifierFlags::Control),
];

/// The bit of the Fn key. macOS sets it for each function key.
const FN_KEY: i64 = 0x2_0000;

/// The result of a successful function of Carbon.
const NO_ERROR: i32 = 0;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C-unwind" {
    /// Writes an array that the caller owns. The function is not thread safe.
    fn CopySymbolicHotKeys(list: *mut Option<NonNull<List>>) -> i32;
}

/// Returns the active shortcuts from the System Settings.
///
/// The list contains only the shortcuts that the app can record. It does not contain
/// the shortcuts of the Apple menu, for example `⌃⌘Q`.
///
/// # Errors
///
/// Returns an error if the thread is not the main thread, or if macOS reports no list.
pub fn system_shortcuts() -> Result<Vec<Shortcut>, Error> {
    MainThreadMarker::new().ok_or(Error::WrongThread)?;
    let mut list = None;
    // SAFETY: The pointer is valid during the call, and the thread is the main thread.
    let status = unsafe { CopySymbolicHotKeys(&raw mut list) };
    match list {
        Some(list) if status == NO_ERROR => {
            // SAFETY: The caller owns the array. Its entries have the documented types.
            let list = unsafe { CFRetained::from_raw(list) };
            Ok(shortcuts_in(&list))
        }
        _ => Err(Error::SystemShortcuts(status)),
    }
}

fn shortcuts_in(list: &List) -> Vec<Shortcut> {
    let entries = list.to_vec().into_iter();
    entries.filter_map(|entry| shortcut_of(&entry)).collect()
}

/// Returns the shortcut of an entry, or `None` if it is not active or not usable.
fn shortcut_of(entry: &CFDictionary<CFString, CFType>) -> Option<Shortcut> {
    let value = |key| entry.get(&CFString::from_static_str(key));
    let number = |key| value(key)?.downcast_ref::<CFNumber>()?.as_i64();
    if !value(IS_ENABLED)?.downcast_ref::<CFBoolean>()?.as_bool() {
        return None;
    }
    let modifiers = number(MODIFIERS)?;
    let flags = CARBON_MODIFIERS
        .iter()
        .filter(|(bit, _)| modifiers & bit != 0)
        .fold(NSEventModifierFlags::empty(), |all, (_, flag)| all | *flag);
    let shortcut = Shortcut::new(u16::try_from(number(KEY_CODE)?).ok()?, flags)?;
    // `Fn+⌃F` and `⌃F` are different shortcuts. The app cannot record the first one.
    (modifiers & FN_KEY == 0 || shortcut.has_function_key()).then_some(shortcut)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_3: i64 = 20;
    const KEY_F: i64 = 3;
    const KEY_F11: i64 = 103;
    const KEY_TAB: i64 = 48;
    /// The key code of a command without keys.
    const NO_KEY: i64 = 65_535;

    fn entry(
        code: i64,
        modifiers: i64,
        is_enabled: bool,
    ) -> CFRetained<CFDictionary<CFString, CFType>> {
        let keys = [KEY_CODE, MODIFIERS, IS_ENABLED].map(CFString::from_static_str);
        let values: [&CFType; 3] = [
            &CFNumber::new_i64(code),
            &CFNumber::new_i64(modifiers),
            CFBoolean::new(is_enabled),
        ];
        let keys = keys.each_ref().map(|key| &**key);
        CFDictionary::from_slices(&keys, &values)
    }

    #[test]
    fn only_active_shortcuts_with_known_keys_count() {
        let entries = [
            entry(KEY_3, 0x300, true),
            entry(KEY_3, 0x1300, false),
            entry(KEY_F11, 0x2_0000, true),
            entry(KEY_F11, 0x2_1800, true),
            // The app cannot record the Tab key and the Fn key.
            entry(KEY_TAB, 0x100, true),
            entry(KEY_F, 0x2_0000, true),
            entry(KEY_F, 0x2_1000, true),
            entry(NO_KEY, 0, true),
        ];
        let entries = entries.each_ref().map(|entry| &**entry);
        let list = CFArray::from_objects(&entries);
        let shortcuts = shortcuts_in(&list).into_iter();
        let texts: Vec<_> = shortcuts.map(|shortcut| shortcut.to_string()).collect();
        assert_eq!(texts, ["⇧⌘3", "F11", "⌃⌥F11"]);
    }

    #[test]
    fn an_entry_of_another_format_is_no_shortcut() {
        let empty = CFDictionary::empty();
        assert_eq!(shortcuts_in(&CFArray::from_objects(&[&*empty])), []);
    }

    #[test]
    fn only_the_main_thread_reads_the_shortcuts() {
        // A test does not run on the main thread.
        assert_eq!(system_shortcuts(), Err(Error::WrongThread));
    }
}
