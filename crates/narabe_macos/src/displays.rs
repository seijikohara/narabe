//! The connected displays.

use std::{cell::Cell, ffi::c_void, mem, ptr::NonNull, rc::Rc};

use block2::RcBlock;
use narabe_core::{
    DesktopSize, Display, DisplayKey, Mode, ModeKey, PhysicalSize, Placement, Point, RefreshRate,
};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSScreen, NSScreenColorSpaceDidChangeNotification, NSWorkspace, NSWorkspaceDidWakeNotification,
    NSWorkspaceScreensDidWakeNotification,
};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFUUID, CGSize};
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayBounds, CGDisplayChangeSummaryFlags, CGDisplayCopyAllDisplayModes,
    CGDisplayCopyDisplayMode, CGDisplayIsBuiltin, CGDisplayMirrorsDisplay, CGDisplayMode,
    CGDisplayRegisterReconfigurationCallback, CGDisplayScreenSize, CGError, CGGetOnlineDisplayList,
    CGMainDisplayID, kCGDisplayShowDuplicateLowResolutionModes, kCGNullDirectDisplay,
};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSNotificationName, NSOperationQueue, NSRunLoop,
    NSRunLoopCommonModes, NSTimer,
};
use objc2_io_kit::kDisplayModeNativeFlag;

use crate::{Error, window::display_id_of};

/// The largest number of displays that the app supports. No Mac supports as many
/// displays.
const MAXIMUM_DISPLAYS: usize = 32;
/// The smallest plausible width and height of a panel in millimeters.
const MINIMUM_LENGTH: f64 = 50.;
/// The largest plausible width and height of a panel in millimeters.
const MAXIMUM_LENGTH: f64 = 3000.;
/// Sizes in millimeters that are really aspect ratios. Televisions and projectors
/// report them.
const ASPECT_RATIOS: [(f64, f64); 4] = [(160., 90.), (160., 100.), (1600., 900.), (1600., 1000.)];
/// The number of seconds without a further change after which the app reads the
/// displays again. macOS reports the displays one after the other when the Mac
/// wakes up.
const SETTLING_TIME: f64 = 1.;

#[link(name = "ColorSync", kind = "framework")]
unsafe extern "C-unwind" {
    /// Returns an object that the caller owns, or null for an unknown display.
    fn CGDisplayCreateUUIDFromDisplayID(display: CGDirectDisplayID) -> Option<NonNull<CFUUID>>;
}

/// Returns the connected displays, the main display first.
///
/// The list contains displays that mirror another display. It contains no
/// display that macOS turned off, for example the display of a closed MacBook.
/// AppKit does not list a display that mirrors another display, so its name is
/// empty.
///
/// # Errors
///
/// Returns an error if macOS does not report the displays, or if the current
/// thread is not the main thread. An empty list means that no display is
/// connected.
pub fn displays() -> Result<Vec<Display>, Error> {
    let main_thread = MainThreadMarker::new().ok_or(Error::WrongThread)?;
    let screens = NSScreen::screens(main_thread);
    let name = |id| {
        screens
            .iter()
            .find(|screen| display_id_of(screen) == Some(id))
            .map(|screen| model_name(&screen.localizedName().to_string()).to_owned())
            .unwrap_or_default()
    };
    let mut ids = online_displays()?;
    // The sort keeps the order of the other displays.
    ids.sort_by_key(|id| *id != CGMainDisplayID());
    Ok(ids
        .into_iter()
        .filter_map(|id| read_display(id, name(id)))
        .collect())
}

/// Removes the number that macOS adds to the names of displays of the same model,
/// for example in "Aoba 27U (2)".
fn model_name(name: &str) -> &str {
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    name.strip_suffix(')')
        .and_then(|name| name.rsplit_once(" ("))
        .filter(|(model, number)| !model.is_empty() && is_number(number))
        .map_or(name, |(model, _)| model)
}

/// Returns `None` if the display was disconnected in the meantime.
fn read_display(id: CGDirectDisplayID, name: String) -> Option<Display> {
    let key = display_key(id)?;
    let state = State::of(id)?;
    let modes = modes(id, state.mode);
    let physical_size = physical_size(CGDisplayScreenSize(id), &modes);
    Some(Display {
        id,
        key: key.clone(),
        name,
        is_builtin: CGDisplayIsBuiltin(id),
        physical_size,
        modes,
        placement: Placement {
            key,
            mode: state.mode,
            origin: state.origin,
            mirrors: state.source.and_then(display_key),
        },
    })
}

pub(crate) fn online_displays() -> Result<Vec<CGDirectDisplayID>, Error> {
    let mut ids = [kCGNullDirectDisplay; MAXIMUM_DISPLAYS];
    let mut count = 0;
    // SAFETY: The array has space for the number of displays in the first
    // argument. Both pointers are valid during the call.
    let error = unsafe {
        CGGetOnlineDisplayList(MAXIMUM_DISPLAYS as u32, ids.as_mut_ptr(), &raw mut count)
    };
    if error != CGError::Success {
        return Err(Error::Displays(error.0));
    }
    Ok(ids[..count as usize].to_vec())
}

/// Returns the permanent identifier of a display.
fn display_key(id: CGDirectDisplayID) -> Option<DisplayKey> {
    // SAFETY: The function accepts each number. The caller owns the result.
    let uuid = unsafe { CFRetained::from_raw(CGDisplayCreateUUIDFromDisplayID(id)?) };
    let text = CFUUID::new_string(None, Some(&uuid))?;
    Some(DisplayKey(text.to_string()))
}

/// The current values of a display that an arrangement can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct State {
    pub(crate) mode: ModeKey,
    pub(crate) origin: Point,
    /// The display whose image this display shows.
    pub(crate) source: Option<CGDirectDisplayID>,
}

impl State {
    /// Returns `None` if the display is not connected.
    pub(crate) fn of(id: CGDirectDisplayID) -> Option<Self> {
        let mode = mode_key(&*CGDisplayCopyDisplayMode(id)?);
        let source = CGDisplayMirrorsDisplay(id);
        let source = (source != kCGNullDirectDisplay).then_some(source);
        let origin = CGDisplayBounds(source.unwrap_or(id)).origin;
        Some(Self {
            mode,
            origin: Point {
                x: origin.x as i32,
                y: origin.y as i32,
            },
            source,
        })
    }
}

/// Returns the mode of a display with the given values. The function changes
/// nothing.
pub(crate) fn find_mode(id: CGDirectDisplayID, key: ModeKey) -> Option<CFRetained<CGDisplayMode>> {
    usable_modes(id)
        .into_iter()
        // The current mode can be missing in the list.
        .chain(CGDisplayCopyDisplayMode(id))
        .find(|mode| mode_key(mode) == key)
}

/// Returns the modes for the desktop, including the variants with fewer pixels.
fn usable_modes(id: CGDirectDisplayID) -> Vec<CFRetained<CGDisplayMode>> {
    // SAFETY: The value is a constant of Core Graphics.
    let with_variants = unsafe { kCGDisplayShowDuplicateLowResolutionModes };
    let options = CFDictionary::from_slices(&[with_variants], &[CFBoolean::new(true)]);
    // SAFETY: The function expects a dictionary with this key and a Boolean value.
    let modes = unsafe { CGDisplayCopyAllDisplayModes(id, Some(options.as_opaque())) };
    let Some(modes) = modes else {
        return Vec::new();
    };
    // SAFETY: The documentation of the function promises an array of modes.
    let modes = unsafe { modes.cast_unchecked::<CGDisplayMode>() };
    modes
        .iter()
        .filter(|mode| CGDisplayMode::is_usable_for_desktop_gui(Some(mode)))
        .collect()
}

fn mode_key(mode: &CGDisplayMode) -> ModeKey {
    let mode = Some(mode);
    ModeKey {
        size: DesktopSize {
            width: CGDisplayMode::width(mode) as u32,
            height: CGDisplayMode::height(mode) as u32,
            pixel_width: CGDisplayMode::pixel_width(mode) as u32,
            pixel_height: CGDisplayMode::pixel_height(mode) as u32,
        },
        refresh_rate: RefreshRate((CGDisplayMode::refresh_rate(mode) * 1000.).round() as u32),
    }
}

/// Returns the modes of a display without duplicates.
fn modes(id: CGDirectDisplayID, current: ModeKey) -> Vec<Mode> {
    let modes = usable_modes(id)
        .into_iter()
        .chain(CGDisplayCopyDisplayMode(id));
    let modes = modes.map(|mode| Mode {
        key: mode_key(&mode),
        is_native: CGDisplayMode::io_flags(Some(&mode)) & kDisplayModeNativeFlag != 0,
    });
    // The display can change between two calls.
    let current = Mode {
        key: current,
        is_native: false,
    };
    let mut modes = without_duplicates(modes.chain([current]));
    mark_native_modes(&mut modes);
    modes
}

fn without_duplicates(modes: impl Iterator<Item = Mode>) -> Vec<Mode> {
    let mut unique: Vec<Mode> = Vec::new();
    for mode in modes {
        match unique.iter_mut().find(|known| known.key == mode.key) {
            Some(known) => known.is_native |= mode.is_native,
            None => unique.push(mode),
        }
    }
    unique
}

/// Marks the modes with the most pixels if macOS marked no mode as native.
fn mark_native_modes(modes: &mut [Mode]) {
    if modes.iter().any(|mode| mode.is_native) {
        return;
    }
    let pixels =
        |mode: &Mode| u64::from(mode.key.size.pixel_width) * u64::from(mode.key.size.pixel_height);
    let maximum = modes.iter().map(pixels).max();
    for mode in modes {
        mode.is_native = Some(pixels(mode)) == maximum;
    }
}

/// Returns the size of the panel in the orientation of the desktop.
fn physical_size(size: CGSize, modes: &[Mode]) -> Option<PhysicalSize> {
    let is_plausible = |length| (MINIMUM_LENGTH..=MAXIMUM_LENGTH).contains(&length);
    let is_aspect_ratio = ASPECT_RATIOS.contains(&(size.width.round(), size.height.round()));
    if !is_plausible(size.width) || !is_plausible(size.height) || is_aspect_ratio {
        return None;
    }
    let is_portrait = modes
        .iter()
        .find(|mode| mode.is_native)
        .is_some_and(|mode| mode.key.size.height > mode.key.size.width);
    let (short, long) = (size.width.min(size.height), size.width.max(size.height));
    let (width, height) = if is_portrait {
        (short, long)
    } else {
        (long, short)
    };
    Some(PhysicalSize { width, height })
}

/// Calls the function on the main thread after a display connects or disconnects
/// and after a mode or a position changes.
///
/// macOS reports each display separately. This function reports them together,
/// after the last one.
///
/// Call the function once, on the main thread.
pub fn follow_displays(on_change: impl Fn() + 'static) {
    if MainThreadMarker::new().is_none() {
        log::error!("Only the main thread can follow the displays");
        return;
    }
    let follower = Box::new(Follower::new(on_change));
    // The follower works until the app quits, so nothing frees it.
    let follower = Box::into_raw(follower);
    // SAFETY: The function has the correct type, and the follower stays valid.
    let error =
        unsafe { CGDisplayRegisterReconfigurationCallback(Some(on_report), follower.cast()) };
    if error != CGError::Success {
        log::error!("Cannot follow the displays: error {}", error.0);
    }
}

/// Calls the function on the main thread after the Mac or its displays wake up.
///
/// macOS reports the Mac and the displays separately. This function reports them
/// together, after the last one. A wake-up does not always change the arrangement,
/// so [`follow_displays`] does not report each one.
///
/// Call the function once, on the main thread.
pub fn follow_wake_ups(on_wake_up: impl Fn() + 'static) {
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: The values are constants of AppKit.
    let names = unsafe {
        [
            NSWorkspaceDidWakeNotification,
            NSWorkspaceScreensDidWakeNotification,
        ]
    };
    follow_notifications(&center, &names, on_wake_up);
}

/// Calls the function on the main thread after a display gets another color profile.
/// [`follow_displays`] does not report the change of a profile.
///
/// Call the function once, on the main thread.
pub fn follow_color_profiles(on_change: impl Fn() + 'static) {
    // SAFETY: The value is a constant of AppKit.
    let name = unsafe { NSScreenColorSpaceDidChangeNotification };
    follow_notifications(&NSNotificationCenter::defaultCenter(), &[name], on_change);
}

/// Calls the function on the main thread after the last one of several
/// notifications.
fn follow_notifications(
    center: &NSNotificationCenter,
    names: &[&NSNotificationName],
    on_change: impl Fn() + 'static,
) {
    if MainThreadMarker::new().is_none() {
        log::error!("Only the main thread can follow the notifications of macOS");
        return;
    }
    let follower = Follower::new(on_change);
    let wait = RcBlock::new(move |_: NonNull<NSNotification>| follower.wait());
    for &name in names {
        // SAFETY: The main queue calls the block on the main thread, which owns the
        // follower.
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                Some(&NSOperationQueue::mainQueue()),
                &wait,
            )
        };
        // The observer works until the app quits.
        mem::forget(observer);
    }
}

/// The function that waits for the last report. Only the main thread uses it.
struct Follower {
    on_change: Rc<dyn Fn()>,
    timer: Cell<Option<Retained<NSTimer>>>,
}

impl Follower {
    fn new(on_change: impl Fn() + 'static) -> Self {
        Self {
            on_change: Rc::new(on_change),
            timer: Cell::new(None),
        }
    }

    /// Calls the function when no other report follows.
    fn wait(&self) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
        let on_change = self.on_change.clone();
        let block = RcBlock::new(move |_: NonNull<NSTimer>| on_change());
        // SAFETY: The timer calls the block on the main thread, which owns the
        // function.
        let timer =
            unsafe { NSTimer::timerWithTimeInterval_repeats_block(SETTLING_TIME, false, &block) };
        // The common modes include the time while a menu is open.
        // SAFETY: The value is a constant of Foundation.
        unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
        self.timer.set(Some(timer));
    }
}

/// Receives a report of macOS. macOS can call the function on the thread that
/// changes a display.
unsafe extern "C-unwind" fn on_report(
    _: CGDirectDisplayID,
    flags: CGDisplayChangeSummaryFlags,
    follower: *mut c_void,
) {
    if flags.contains(CGDisplayChangeSummaryFlags::BeginConfigurationFlag) {
        return;
    }
    let follower: *const Follower = follower.cast_const().cast();
    let wait = RcBlock::new(move || {
        // SAFETY: `follow_displays` never frees the follower. This block runs on
        // the main thread, which owns it.
        unsafe { &*follower }.wait();
    });
    // SAFETY: The main queue calls the block on the main thread. The block only
    // contains a pointer, which each thread can move.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&wait) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(width: u32, height: u32, scale: u32) -> Mode {
        Mode {
            key: ModeKey {
                size: DesktopSize {
                    width,
                    height,
                    pixel_width: width * scale,
                    pixel_height: height * scale,
                },
                refresh_rate: RefreshRate(60_000),
            },
            is_native: false,
        }
    }

    fn native(mode: Mode) -> Mode {
        Mode {
            is_native: true,
            ..mode
        }
    }

    #[test]
    fn the_name_of_a_model_has_no_number() {
        for (name, model) in [
            ("Aoba 27U", "Aoba 27U"),
            ("Aoba 27U (1)", "Aoba 27U"),
            ("Aoba 27U (12)", "Aoba 27U"),
            ("Display (HDMI)", "Display (HDMI)"),
            ("Display ()", "Display ()"),
            (" (1)", " (1)"),
            ("", ""),
        ] {
            assert_eq!(model_name(name), model);
        }
    }

    #[test]
    fn a_duplicate_can_be_the_native_mode() {
        let modes = [mode(800, 600, 1), mode(1920, 1080, 2)];
        let unique = without_duplicates(modes.into_iter().chain([native(modes[1])]));
        assert_eq!(unique, [modes[0], native(modes[1])]);
    }

    #[test]
    fn the_modes_with_the_most_pixels_replace_a_missing_native_mode() {
        let small = mode(800, 600, 1);
        let mut modes = [small, mode(1920, 1080, 2), mode(3840, 2160, 1)];
        mark_native_modes(&mut modes);
        assert_eq!(modes.map(|mode| mode.is_native), [false, true, true]);
        let mut modes = [native(small), mode(1920, 1080, 2)];
        mark_native_modes(&mut modes);
        assert_eq!(modes.map(|mode| mode.is_native), [true, false]);
    }

    #[test]
    fn an_implausible_size_is_unknown() {
        let modes = [native(mode(1920, 1080, 1))];
        let size = |width, height| physical_size(CGSize { width, height }, &modes);
        for (width, height) in [
            (0., 0.),
            (598., 0.),
            (10., 6.),
            (16_000., 9000.),
            (160., 90.),
            (1600., 900.),
        ] {
            assert_eq!(size(width, height), None);
        }
        let panel = PhysicalSize {
            width: 598.4,
            height: 340.8,
        };
        assert_eq!(size(598.4, 340.8), Some(panel));
    }

    #[test]
    fn the_size_of_a_turned_panel_is_upright() {
        let modes = [native(mode(1080, 1920, 1))];
        let upright = PhysicalSize {
            width: 340.,
            height: 600.,
        };
        for (width, height) in [(600., 340.), (340., 600.)] {
            let size = physical_size(CGSize { width, height }, &modes);
            assert_eq!(size, Some(upright));
        }
    }

    #[test]
    fn a_failed_reading_is_not_an_empty_list() {
        // A test does not run on the main thread.
        assert_eq!(displays(), Err(Error::WrongThread));
    }

    /// The Mac can have no display.
    #[test]
    fn each_connected_display_offers_its_current_mode() {
        for id in online_displays().unwrap() {
            let display = read_display(id, String::new()).unwrap();
            let current = display.placement.mode;
            assert!(display.modes.iter().any(|mode| mode.key == current));
            assert!(display.modes.iter().any(|mode| mode.is_native));
            for (index, mode) in display.modes.iter().enumerate() {
                assert!(find_mode(id, mode.key).is_some());
                assert!(
                    !display.modes[..index]
                        .iter()
                        .any(|other| other.key == mode.key)
                );
            }
        }
    }
}
