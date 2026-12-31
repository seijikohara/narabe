//! The functions of macOS that the app needs.
//!
//! The tests replace them, because a test must not change the displays of the
//! user.

use std::any::Any;

use futures_channel::mpsc::UnboundedSender;
use narabe_core::{Display, Layout, LengthUnit};
use narabe_macos::{
    BrightnessControl, BrightnessMethod, Error, HotKeyError, HotKeys, KeyMonitor, KeyPress,
    Lifetime, Shortcut,
};

/// Reads the displays and changes their arrangement.
pub trait System {
    /// Returns an error if the list is unknown. No display is connected if the list
    /// is empty.
    fn displays(&self) -> Result<Vec<Display>, Error>;
    fn arrange(
        &self,
        layout: &Layout,
        displays: &[Display],
        lifetime: Lifetime,
    ) -> Result<(), Error>;
    /// Restores the arrangement that macOS keeps after the app quits. macOS reports
    /// no result.
    fn restore_permanent_arrangement(&self);
    /// Returns the unit for the diagonal of a display in the region of the user.
    fn length_unit(&self) -> LengthUnit;
    /// Returns the active shortcuts from the System Settings.
    fn system_shortcuts(&self) -> Result<Vec<Shortcut>, Error>;
    /// Sends the pressed keys to the recording and not to the menus of the app. The
    /// menus get the keys again when the returned value is dropped.
    fn record_keys(&self, keys: UnboundedSender<KeyPress>) -> Result<Box<dyn Any>, Error>;
}

/// Changes the brightness of one display. The worker thread owns the values.
pub trait Dimmer {
    fn method(&self) -> BrightnessMethod;
    fn level(&mut self) -> Result<f32, Error>;
    fn set_level(&mut self, level: f32) -> Result<(), Error>;
    /// Restores the image that an earlier control of the display darkened.
    fn restore_image(&self);
    /// Forgets the identifiers of the dark displays that are not in `connected`.
    /// Another display can have such an identifier now.
    fn disconnect_images(connected: &[Display]);
    /// Returns whether [`Self::reset_images`] is necessary, because a dark image has
    /// another table now, or possibly another color profile.
    fn needs_reset(&self) -> bool;
    /// Restores the images of all displays, and reads their color profiles again.
    /// Set the level of each display again after the call.
    fn reset_images(&self);
    /// Accepts the current images after a reset that [`Self::needs_reset`] caused.
    /// macOS can reject the levels, and the next check must not start another reset.
    fn settle_images(&self);
}

/// Registers the shortcuts that work in every app.
pub trait ShortcutRegistry {
    /// Replaces all shortcuts. Returns an error for each one that is not available.
    fn replace(&mut self, shortcuts: Vec<Shortcut>) -> Vec<HotKeyError>;
}

/// The Mac on which the app runs.
pub struct ThisMac;

impl System for ThisMac {
    fn displays(&self) -> Result<Vec<Display>, Error> {
        narabe_macos::displays()
    }

    fn arrange(
        &self,
        layout: &Layout,
        displays: &[Display],
        lifetime: Lifetime,
    ) -> Result<(), Error> {
        narabe_macos::arrange(layout, displays, lifetime)
    }

    fn restore_permanent_arrangement(&self) {
        narabe_macos::restore_permanent_arrangement();
    }

    fn length_unit(&self) -> LengthUnit {
        if narabe_macos::uses_metric_system() {
            LengthUnit::Centimeters
        } else {
            LengthUnit::Inches
        }
    }

    fn system_shortcuts(&self) -> Result<Vec<Shortcut>, Error> {
        narabe_macos::system_shortcuts()
    }

    fn record_keys(&self, keys: UnboundedSender<KeyPress>) -> Result<Box<dyn Any>, Error> {
        let monitor = KeyMonitor::new(move |press| {
            // The recording can end before macOS removes the monitor.
            let _ = keys.unbounded_send(press);
        })?;
        Ok(Box::new(monitor))
    }
}

impl Dimmer for BrightnessControl {
    fn method(&self) -> BrightnessMethod {
        Self::method(self)
    }

    fn level(&mut self) -> Result<f32, Error> {
        Self::level(self)
    }

    fn set_level(&mut self, level: f32) -> Result<(), Error> {
        Self::set_level(self, level)
    }

    fn restore_image(&self) {
        Self::restore_image(self);
    }

    fn disconnect_images(connected: &[Display]) {
        Self::disconnect_images(connected);
    }

    fn needs_reset(&self) -> bool {
        Self::needs_reset(self)
    }

    fn reset_images(&self) {
        Self::reset_images(self);
    }

    fn settle_images(&self) {
        Self::settle_images(self);
    }
}

impl ShortcutRegistry for HotKeys {
    fn replace(&mut self, shortcuts: Vec<Shortcut>) -> Vec<HotKeyError> {
        Self::replace(self, shortcuts)
    }
}
