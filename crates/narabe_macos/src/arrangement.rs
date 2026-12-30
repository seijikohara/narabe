//! Changes of the modes and the positions.

use std::ptr;

use narabe_core::{Display, DisplayKey, Layout};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{
    CGBeginDisplayConfiguration, CGCancelDisplayConfiguration, CGCompleteDisplayConfiguration,
    CGConfigureDisplayMirrorOfDisplay, CGConfigureDisplayOrigin, CGConfigureDisplayWithDisplayMode,
    CGConfigureOption, CGDirectDisplayID, CGDisplayConfigRef, CGDisplayMode, CGError,
    CGRestorePermanentDisplayConfiguration, kCGNullDirectDisplay,
};

use crate::{
    Error,
    displays::{State, find_mode},
};

/// How long macOS keeps an arrangement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifetime {
    /// macOS restores the last permanent arrangement when the app quits. A crash
    /// therefore never leaves the user with an unreadable display.
    UntilQuit,
    /// macOS keeps the arrangement for these displays.
    Permanent,
}

/// Applies an arrangement to the connected displays in one step.
///
/// An arrangement until the app quits changes only the differences from the current
/// state. A permanent arrangement contains the mode, the position, and the source of
/// each display. macOS then also keeps the values that a trial has already changed.
///
/// # Errors
///
/// Returns an error if a display is not connected, if a display does not offer
/// its mode, or if macOS rejects the arrangement. The displays do not change in
/// this case.
pub fn arrange(layout: &Layout, displays: &[Display], lifetime: Lifetime) -> Result<(), Error> {
    let changes = plan(layout, displays, lifetime)?;
    if changes.is_empty() {
        return Ok(());
    }
    let configuration = Configuration::begin()?;
    for change in &changes {
        configuration.add(change)?;
    }
    configuration.complete(match lifetime {
        Lifetime::UntilQuit => CGConfigureOption::ForAppOnly,
        Lifetime::Permanent => CGConfigureOption::Permanently,
    })
}

/// Restores the last permanent arrangement of macOS for the connected displays.
///
/// macOS reports no result. Read the displays again to see the arrangement.
pub fn restore_permanent_arrangement() {
    CGRestorePermanentDisplayConfiguration();
}

/// One value of a display.
#[derive(Debug, PartialEq)]
enum Change {
    /// The display shows the image of another display, or its own image.
    Source(CGDirectDisplayID, Option<CGDirectDisplayID>),
    Mode(CGDirectDisplayID, CFRetained<CGDisplayMode>),
    Origin(CGDirectDisplayID, narabe_core::Point),
}

/// Returns the values that macOS must apply for an arrangement. The function only
/// reads.
fn plan(layout: &Layout, displays: &[Display], lifetime: Lifetime) -> Result<Vec<Change>, Error> {
    // The documentation of macOS does not promise that an empty permanent change
    // confirms the changes until the app quits.
    let is_complete = lifetime == Lifetime::Permanent;
    let mut changes = Vec::new();
    for (id, target) in targets(layout, displays)? {
        let current = State::of(id).ok_or(Error::NotConnected)?;
        if is_complete || target.source != current.source {
            changes.push(Change::Source(id, target.source));
        }
        if is_complete || target.mode != current.mode {
            let mode = find_mode(id, target.mode)
                .ok_or_else(|| Error::NoMode(target.mode.size.to_string()))?;
            changes.push(Change::Mode(id, mode));
        }
        // A display has no position of its own while it mirrors another display. A
        // position would end the mirroring.
        let has_origin = target.source.is_none();
        let has_other_origin = target.origin != current.origin || current.source.is_some();
        if has_origin && (is_complete || has_other_origin) {
            changes.push(Change::Origin(id, target.origin));
        }
    }
    Ok(changes)
}

/// Returns the state that each display gets.
fn targets(
    layout: &Layout,
    displays: &[Display],
) -> Result<Vec<(CGDirectDisplayID, State)>, Error> {
    let id = |key: &DisplayKey| {
        let display = displays.iter().find(|display| &display.key == key);
        display.map(|display| display.id).ok_or(Error::NotConnected)
    };
    let target = |placement: &narabe_core::Placement| {
        let state = State {
            mode: placement.mode,
            origin: placement.origin,
            source: placement.mirrors.as_ref().map(id).transpose()?,
        };
        Ok((id(&placement.key)?, state))
    };
    layout.placements.iter().map(target).collect()
}

/// A set of changes that macOS applies in one step.
struct Configuration {
    reference: CGDisplayConfigRef,
}

impl Configuration {
    fn begin() -> Result<Self, Error> {
        let mut reference = ptr::null_mut();
        // SAFETY: The pointer is valid during the call.
        check(unsafe { CGBeginDisplayConfiguration(&raw mut reference) })?;
        Ok(Self { reference })
    }

    fn add(&self, change: &Change) -> Result<(), Error> {
        // SAFETY: The configuration is open until macOS completes or cancels it.
        // The modes are valid objects, and the options can be null.
        check(unsafe {
            match change {
                Change::Source(id, source) => CGConfigureDisplayMirrorOfDisplay(
                    self.reference,
                    *id,
                    source.unwrap_or(kCGNullDirectDisplay),
                ),
                Change::Mode(id, mode) => {
                    CGConfigureDisplayWithDisplayMode(self.reference, *id, Some(mode), None)
                }
                Change::Origin(id, origin) => {
                    CGConfigureDisplayOrigin(self.reference, *id, origin.x, origin.y)
                }
            }
        })
    }

    fn complete(self, option: CGConfigureOption) -> Result<(), Error> {
        let reference = self.reference;
        // The function ends the configuration, also if it returns an error.
        std::mem::forget(self);
        // SAFETY: The configuration is open.
        check(unsafe { CGCompleteDisplayConfiguration(reference, option) })
    }
}

/// Discards the changes if one of them failed.
impl Drop for Configuration {
    fn drop(&mut self) {
        // SAFETY: `complete` does not drop the value, so the configuration is open.
        let error = unsafe { CGCancelDisplayConfiguration(self.reference) };
        if error != CGError::Success {
            log::warn!("Cannot cancel the arrangement: error {}", error.0);
        }
    }
}

fn check(error: CGError) -> Result<(), Error> {
    if error == CGError::Success {
        Ok(())
    } else {
        Err(Error::Arrangement(error.0))
    }
}

#[cfg(test)]
mod tests {
    use narabe_core::{DesktopSize, Mode, ModeKey, Placement, Point, RefreshRate};
    use objc2_core_graphics::CGMainDisplayID;

    use super::*;

    const MODE: ModeKey = ModeKey {
        size: DesktopSize {
            width: 123,
            height: 45,
            pixel_width: 123,
            pixel_height: 45,
        },
        refresh_rate: RefreshRate(60_000),
    };

    fn display(id: CGDirectDisplayID, key: &str, mode: ModeKey) -> Display {
        let key = DisplayKey(key.to_owned());
        Display {
            id,
            key: key.clone(),
            name: "Display".to_owned(),
            is_builtin: false,
            physical_size: None,
            modes: vec![Mode {
                key: mode,
                is_native: true,
            }],
            placement: Placement {
                key,
                mode,
                origin: Point::default(),
                mirrors: None,
            },
        }
    }

    /// Returns the main display of the Mac with its current state. The Mac can
    /// have no display.
    fn main_display() -> Option<Display> {
        let id = CGMainDisplayID();
        Some(display(id, "main", State::of(id)?.mode))
    }

    #[test]
    fn an_arrangement_needs_all_displays() {
        const UNKNOWN: CGDirectDisplayID = CGDirectDisplayID::MAX;
        let [first, mut second] = ["A", "B"].map(|key| display(UNKNOWN, key, MODE));
        let layout = Layout::of(&[first.clone(), second.clone()]);
        let displays = [first.clone()];
        assert_eq!(targets(&layout, &displays), Err(Error::NotConnected));
        // The source of a mirror is also necessary.
        second.placement.mirrors = Some(first.key);
        let layout = Layout::of(&[second.clone()]);
        assert_eq!(
            targets(&layout, &[second.clone()]),
            Err(Error::NotConnected)
        );
        // The caller has an old list of the displays.
        second.placement.mirrors = None;
        let layout = Layout::of(&[second.clone()]);
        let displays = [second];
        for lifetime in [Lifetime::UntilQuit, Lifetime::Permanent] {
            let result = plan(&layout, &displays, lifetime);
            assert_eq!(result, Err(Error::NotConnected));
        }
    }

    #[test]
    fn the_current_arrangement_needs_no_change() {
        if let Some(display) = main_display() {
            let layout = Layout::of(std::slice::from_ref(&display));
            let changes = plan(&layout, &[display], Lifetime::UntilQuit);
            assert_eq!(changes, Ok(Vec::new()));
        }
    }

    #[test]
    fn a_permanent_arrangement_contains_each_value() {
        /// No Mac has a display with this identifier.
        const OTHER: CGDirectDisplayID = CGDirectDisplayID::MAX;
        let Some(display) = main_display() else {
            return;
        };
        let id = display.id;
        let mode = find_mode(id, display.placement.mode).unwrap();
        let mut layout = Layout::of(std::slice::from_ref(&display));
        let displays = [display, self::display(OTHER, "other", MODE)];
        let changes = plan(&layout, &displays, Lifetime::Permanent);
        let expected = [
            Change::Source(id, None),
            Change::Mode(id, mode.clone()),
            Change::Origin(id, Point::default()),
        ];
        assert_eq!(changes, Ok(expected.into()));
        // macOS ends the mirroring of a display that gets a position.
        layout.placements[0].mirrors = Some(DisplayKey("other".to_owned()));
        let changes = plan(&layout, &displays, Lifetime::Permanent);
        let expected = [Change::Source(id, Some(OTHER)), Change::Mode(id, mode)];
        assert_eq!(changes, Ok(expected.into()));
    }

    #[test]
    fn a_trial_changes_only_the_differences() {
        let Some(display) = main_display() else {
            return;
        };
        let mut layout = Layout::of(std::slice::from_ref(&display));
        let origin = Point { x: 10, y: -20 };
        layout.placements[0].origin = origin;
        let displays = [display];
        let change = Change::Origin(displays[0].id, origin);
        let plan = |layout: &Layout| plan(layout, &displays, Lifetime::UntilQuit);
        assert_eq!(plan(&layout), Ok(vec![change]));
        layout.placements[0].mode = MODE;
        let error = Error::NoMode("123 × 45".to_owned());
        assert_eq!(plan(&layout), Err(error));
    }
}
