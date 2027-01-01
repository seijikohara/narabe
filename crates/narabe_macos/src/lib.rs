//! The macOS functions that Narabe needs.
//!
//! This crate contains all calls to the frameworks of macOS and therefore all
//! `unsafe` code of the app. It does not depend on a user interface framework.

mod arrangement;
mod av_service;
mod brightness;
mod defaults;
mod displays;
mod error;
mod hotkey;
mod instance;
mod key_monitor;
mod login_item;
mod private;
mod status_item;
mod system;
mod system_shortcuts;
mod window;

pub use arrangement::{Lifetime, arrange, restore_permanent_arrangement};
pub use brightness::{BrightnessControl, BrightnessMethod};
pub use defaults::{read_text, write_text};
pub use displays::{displays, follow_color_profiles, follow_displays, follow_wake_ups};
pub use error::Error;
pub use hotkey::{HotKeyError, HotKeys, Shortcut};
pub use instance::show_earlier_instance;
pub use key_monitor::{KeyMonitor, KeyPress};
pub use login_item::{
    LoginItemStatus, add_login_item, login_item_status, open_login_item_settings, remove_login_item,
};
pub use status_item::{ItemPosition, StatusItem, StatusItemEvent};
pub use system::uses_metric_system;
pub use system_shortcuts::system_shortcuts;
pub use window::{NativeWindow, free_closed_windows, pointer_display};
