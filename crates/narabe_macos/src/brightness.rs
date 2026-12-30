//! The brightness of the displays.

use std::{
    collections::HashMap,
    ffi::{CStr, c_void},
    mem,
    ptr::NonNull,
    sync::{Mutex, MutexGuard, OnceLock, PoisonError},
};

use narabe_core::{Display, DisplayKey, ddc};
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayRestoreColorSyncSettings, CGError, CGSetDisplayTransferByFormula,
};

use crate::{Error, av_service::AvService, private::function};

const DISPLAY_SERVICES: &CStr =
    c"/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices";
/// The value of macOS for the brightness 0 of the app. The backlight is off at 0.
/// The brightness keys of a Mac change the value by the same amount.
const MINIMUM_BACKLIGHT: f32 = 1. / 16.;
/// The part of the light that a darkened image keeps at the brightness 0. Texts
/// stay readable in a bright room.
const MINIMUM_LIGHT: f32 = 0.2;

/// How the app changes the brightness of a display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrightnessMethod {
    /// macOS controls the backlight. Displays of Apple use this method.
    System,
    /// The app sends a command over the cable (DDC/CI).
    Command,
    /// The app darkens the image, because the display accepts no command.
    Image,
}

/// Changes the brightness of one display.
///
/// Create and use the value on a background thread. The answer of an external
/// display needs up to a few hundred milliseconds.
#[derive(Debug)]
pub struct BrightnessControl {
    key: DisplayKey,
    channel: Channel,
}

/// The way to the display.
#[derive(Debug)]
enum Channel {
    System {
        display: CGDirectDisplayID,
        services: &'static DisplayServices,
    },
    Command {
        service: AvService,
        /// The largest value of the display.
        maximum: u16,
    },
    Image {
        display: CGDirectDisplayID,
    },
}

impl BrightnessControl {
    /// Finds the best method for a display. The function changes nothing.
    ///
    /// Create a new value after a display connects or disconnects. An external
    /// display can need some time before it answers. A later value can therefore
    /// have another method.
    pub fn new(display: &Display) -> Self {
        let channel = Channel::system(display)
            .or_else(|| Channel::command(display))
            .unwrap_or(Channel::Image {
                display: display.id,
            });
        Self {
            key: display.key.clone(),
            channel,
        }
    }

    /// Returns the method.
    pub fn method(&self) -> BrightnessMethod {
        match self.channel {
            Channel::System { .. } => BrightnessMethod::System,
            Channel::Command { .. } => BrightnessMethod::Command,
            Channel::Image { .. } => BrightnessMethod::Image,
        }
    }

    /// Returns the current brightness from 0 to 1.
    ///
    /// For [`BrightnessMethod::Image`], the result is the last value that the app
    /// set, or 1.
    ///
    /// # Errors
    ///
    /// Returns an error if the display does not answer.
    pub fn level(&mut self) -> Result<f32, Error> {
        match &mut self.channel {
            Channel::System { display, services } => {
                let backlight = services.backlight(*display).ok_or(Error::Brightness)?;
                Ok(level_of(backlight, MINIMUM_BACKLIGHT))
            }
            Channel::Command { service, maximum } => {
                let value = service.value(ddc::BRIGHTNESS).ok_or(Error::Brightness)?;
                *maximum = value.maximum.max(1);
                Ok((f32::from(value.current) / f32::from(*maximum)).min(1.))
            }
            Channel::Image { .. } => {
                let darkened = darkened_displays();
                Ok(darkened
                    .get(&self.key)
                    .map_or(1., |darkened| darkened.level))
            }
        }
    }

    /// Changes the brightness. The function limits the value to the range from 0
    /// to 1. The image stays visible at 0.
    ///
    /// # Errors
    ///
    /// Returns an error if the display does not accept the value.
    pub fn set_level(&mut self, level: f32) -> Result<(), Error> {
        let level = level.clamp(0., 1.);
        let is_changed = match &self.channel {
            Channel::System { display, services } => {
                services.set_backlight(*display, value_of(level, MINIMUM_BACKLIGHT))
            }
            Channel::Command { service, maximum } => {
                let value = (level * f32::from(*maximum)).round() as u16;
                service.set_value(ddc::BRIGHTNESS, value)
            }
            Channel::Image { display } => set_light(
                &ThisMac,
                &mut darkened_displays(),
                *display,
                &self.key,
                level,
            ),
        };
        is_changed.then_some(()).ok_or(Error::Brightness)
    }

    /// Restores the image that an earlier control of the display darkened. The
    /// function changes nothing if the app did not darken the image.
    ///
    /// Call the function if the method changes from [`BrightnessMethod::Image`] to
    /// another one. The display would otherwise be too dark, because both methods
    /// have an effect.
    pub fn restore_image(&self) {
        restore_light(&ThisMac, &mut darkened_displays(), &self.key);
    }
}

impl Channel {
    fn system(display: &Display) -> Option<Self> {
        let services = DisplayServices::get()?;
        let display = display.id;
        services
            .backlight(display)
            .map(|_| Self::System { display, services })
    }

    fn command(display: &Display) -> Option<Self> {
        if display.is_builtin {
            return None;
        }
        let service = AvService::of(display.id)?;
        let Some(value) = service.value(ddc::BRIGHTNESS) else {
            log::info!(
                "{} does not answer the commands of {service:?}",
                display.name
            );
            return None;
        };
        let maximum = value.maximum;
        (maximum > 0).then_some(Self::Command { service, maximum })
    }
}

/// Returns the value between `minimum` and 1 for a brightness.
fn value_of(level: f32, minimum: f32) -> f32 {
    minimum + level * (1. - minimum)
}

/// Returns the brightness for a value between `minimum` and 1. The user can set a
/// smaller value with the keyboard.
fn level_of(value: f32, minimum: f32) -> f32 {
    ((value - minimum) / (1. - minimum)).clamp(0., 1.)
}

type CanChangeBrightness = unsafe extern "C-unwind" fn(CGDirectDisplayID) -> bool;
type GetBrightness = unsafe extern "C-unwind" fn(CGDirectDisplayID, *mut f32) -> i32;
type SetBrightness = unsafe extern "C-unwind" fn(CGDirectDisplayID, f32) -> i32;

/// The private functions that control the backlight of a display of Apple.
#[derive(Debug)]
struct DisplayServices {
    can_change: CanChangeBrightness,
    get: GetBrightness,
    set: SetBrightness,
}

impl DisplayServices {
    const SUCCESS: i32 = 0;

    fn get() -> Option<&'static Self> {
        static SERVICES: OnceLock<Option<DisplayServices>> = OnceLock::new();
        let load = || {
            // SAFETY: The types are the types of the functions in the source code
            // of `MonitorControl`.
            Some(unsafe {
                Self {
                    can_change: mem::transmute::<NonNull<c_void>, CanChangeBrightness>(function(
                        DISPLAY_SERVICES,
                        c"DisplayServicesCanChangeBrightness",
                    )?),
                    get: mem::transmute::<NonNull<c_void>, GetBrightness>(function(
                        DISPLAY_SERVICES,
                        c"DisplayServicesGetBrightness",
                    )?),
                    set: mem::transmute::<NonNull<c_void>, SetBrightness>(function(
                        DISPLAY_SERVICES,
                        c"DisplayServicesSetBrightness",
                    )?),
                }
            })
        };
        SERVICES.get_or_init(load).as_ref()
    }

    /// Returns the value of the backlight from 0 to 1. Returns `None` if macOS
    /// does not control the backlight.
    fn backlight(&self, display: CGDirectDisplayID) -> Option<f32> {
        let mut value = 0.;
        // SAFETY: The functions accept each number. The pointer is valid during the
        // call.
        let is_read = unsafe {
            (self.can_change)(display) && (self.get)(display, &raw mut value) == Self::SUCCESS
        };
        is_read.then_some(value)
    }

    fn set_backlight(&self, display: CGDirectDisplayID, value: f32) -> bool {
        // SAFETY: The function accepts each number.
        unsafe { (self.set)(display, value) == Self::SUCCESS }
    }
}

/// The functions of macOS that change the light of an image. The tests replace
/// them, because a test must not change the displays of the user.
trait Light {
    /// Limits the light of each color to a part of the maximum. Returns whether
    /// macOS accepted the change.
    fn darken(&self, display: CGDirectDisplayID, light: f32) -> bool;
    /// Restores the images of all displays with their current color profiles.
    fn restore_all(&self);
}

/// The displays of this Mac.
struct ThisMac;

impl Light for ThisMac {
    fn darken(&self, display: CGDirectDisplayID, light: f32) -> bool {
        const MINIMUM: f32 = 0.;
        /// The image keeps the relation between its colors.
        const GAMMA: f32 = 1.;
        let error = CGSetDisplayTransferByFormula(
            display, MINIMUM, light, GAMMA, MINIMUM, light, GAMMA, MINIMUM, light, GAMMA,
        );
        error == CGError::Success
    }

    fn restore_all(&self) {
        CGDisplayRestoreColorSyncSettings();
    }
}

/// A display whose image the app darkens.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Darkened {
    display: CGDirectDisplayID,
    level: f32,
}

type DarkenedDisplays = HashMap<DisplayKey, Darkened>;

/// Returns the displays whose images the app darkens.
///
/// The values do not belong to a [`BrightnessControl`], because the brightness
/// must survive a new control for the same display.
fn darkened_displays() -> MutexGuard<'static, DarkenedDisplays> {
    static DISPLAYS: OnceLock<Mutex<DarkenedDisplays>> = OnceLock::new();
    DISPLAYS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Darkens the image of a display. The brightness 1 restores the image. Returns
/// whether macOS accepted the change.
fn set_light(
    mac: &impl Light,
    displays: &mut DarkenedDisplays,
    display: CGDirectDisplayID,
    key: &DisplayKey,
    level: f32,
) -> bool {
    if level >= 1. {
        restore_light(mac, displays, key);
        return true;
    }
    let is_darkened = mac.darken(display, value_of(level, MINIMUM_LIGHT));
    if is_darkened {
        displays.insert(key.clone(), Darkened { display, level });
    }
    is_darkened
}

/// Restores the image of a display that the app darkened.
///
/// macOS can restore only all images together. The function therefore darkens the
/// other images again. An earlier copy of the image settings is no alternative,
/// because the user can select another color profile in the meantime.
fn restore_light(mac: &impl Light, displays: &mut DarkenedDisplays, key: &DisplayKey) {
    if displays.remove(key).is_none() {
        return;
    }
    mac.restore_all();
    for (key, Darkened { display, level }) in displays {
        if !mac.darken(*display, value_of(*level, MINIMUM_LIGHT)) {
            log::warn!("Cannot darken the image of {} again", key.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        collections::BTreeMap,
    };

    use super::*;

    #[test]
    fn a_control_works_on_a_background_thread() {
        fn assert_send<Type: Send>() {}
        assert_send::<BrightnessControl>();
    }

    #[test]
    fn the_image_stays_visible_at_the_lowest_brightness() {
        for minimum in [MINIMUM_BACKLIGHT, MINIMUM_LIGHT] {
            assert_eq!(value_of(0., minimum), minimum);
            assert_eq!(value_of(1., minimum), 1.);
            for level in [0., 0.25, 0.5, 1.] {
                let difference = level_of(value_of(level, minimum), minimum) - level;
                assert!(difference.abs() < 1e-6);
            }
            // The keyboard can turn the backlight off.
            assert_eq!(level_of(0., minimum), 0.);
        }
    }

    #[test]
    fn an_image_that_the_app_did_not_darken_has_the_full_brightness() {
        let mut control = BrightnessControl {
            key: key("unknown"),
            channel: Channel::Image { display: 0 },
        };
        assert_eq!(control.method(), BrightnessMethod::Image);
        assert_eq!(control.level(), Ok(1.));
    }

    /// The light of each display. A display without an entry has its original image.
    #[derive(Default)]
    struct FakeMac {
        lights: RefCell<BTreeMap<CGDirectDisplayID, f32>>,
        restorations: Cell<usize>,
        rejects_changes: bool,
    }

    impl Light for FakeMac {
        fn darken(&self, display: CGDirectDisplayID, light: f32) -> bool {
            if !self.rejects_changes {
                self.lights.borrow_mut().insert(display, light);
            }
            !self.rejects_changes
        }

        fn restore_all(&self) {
            self.lights.borrow_mut().clear();
            self.restorations.set(self.restorations.get() + 1);
        }
    }

    fn key(name: &str) -> DisplayKey {
        DisplayKey(name.to_owned())
    }

    #[test]
    fn a_restored_image_does_not_change_the_other_images() {
        let mac = FakeMac::default();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
        assert!(set_light(&mac, &mut displays, 2, &key("B"), 0.));
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 1.));
        assert_eq!(*mac.lights.borrow(), BTreeMap::from([(2, MINIMUM_LIGHT)]));
        assert_eq!(displays.len(), 1);
        assert_eq!(displays[&key("B")].level, 0.);
    }

    #[test]
    fn an_original_image_needs_no_restoration() {
        let mac = FakeMac::default();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 1.));
        assert_eq!(mac.restorations.get(), 0);
    }

    #[test]
    fn a_rejected_change_keeps_the_brightness() {
        let mac = FakeMac {
            rejects_changes: true,
            ..FakeMac::default()
        };
        let mut displays = DarkenedDisplays::new();
        assert!(!set_light(&mac, &mut displays, 1, &key("A"), 0.5));
        assert!(displays.is_empty());
    }

    #[test]
    fn an_unknown_display_has_no_backlight() {
        let services = DisplayServices::get();
        assert!(
            services.is_none_or(|services| services.backlight(CGDirectDisplayID::MAX).is_none())
        );
    }
}
