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
    CGDirectDisplayID, CGDisplayGammaTableCapacity, CGDisplayRestoreColorSyncSettings, CGError,
    CGGetDisplayTransferByTable, CGSetDisplayTransferByTable,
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
/// The smallest maximum of a table that the app accepts as the original one. An
/// image with a darker original table would stay dark at each brightness.
const MINIMUM_MAXIMUM: f32 = 0.5;
/// The number of further resets for a new color profile, if the app reads its own table
/// after a reset. All dark images become bright for a moment during each reset.
const MAXIMUM_REREADINGS: usize = 3;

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

    /// Forgets the identifiers of the displays that are not connected any more. macOS
    /// can give the identifier of a dark display to another one, whose image must not
    /// become dark. The displays keep the results of [`Self::level`].
    ///
    /// Call the function with all connected displays after each change of them, and
    /// before the other functions.
    pub fn disconnect_images(connected: &[Display]) {
        disconnect(&mut darkened_displays(), |key, id| {
            let mut connected = connected.iter();
            connected.any(|display| display.key == *key && display.id == id)
        });
    }

    /// Returns whether an image that the app darkened has another table now, or
    /// possibly another color profile. Then call [`Self::reset_images`].
    ///
    /// The reset itself can cause a report of macOS about the profiles. Without the
    /// check, each reset would start the next one.
    pub fn needs_reset(&self) -> bool {
        needs_reset(&ThisMac, &darkened_displays())
    }

    /// Restores the images of all displays that the app darkened, and reads the
    /// tables of their color profiles again. The displays keep the results of
    /// [`Self::level`].
    ///
    /// Call the function after a change of the displays or of a color profile. Then
    /// set the brightness of each display with [`BrightnessMethod::Image`] again.
    pub fn reset_images(&self) {
        reset_light(&ThisMac, &mut darkened_displays());
    }

    /// Accepts the current tables of the dark images. [`Self::needs_reset`] then
    /// ignores a table that macOS set instead of the table of the app, until macOS
    /// sets another one.
    ///
    /// Call the function after a reset that [`Self::needs_reset`] caused, and after the
    /// change of each image. Without the call, an image that macOS never darkens would
    /// cause a reset for each report.
    pub fn settle_images(&self) {
        settle(&ThisMac, &mut darkened_displays());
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

/// The light of the colors red, green, and blue for each value of a pixel, from 0
/// to 1. The color profile of a display sets the table.
type Table = [Vec<f32>; 3];

/// Returns the table with less light.
fn scaled(table: &Table, light: f32) -> Table {
    table
        .each_ref()
        .map(|values| values.iter().map(|value| value * light).collect())
}

/// Returns whether two tables are equal except for the rounding of macOS.
fn is_same_table(first: &Table, second: &Table) -> bool {
    /// macOS can round the values down to 8 bits, which is a difference of up to
    /// 1/255 (0.0039).
    const PRECISION: f32 = 0.005;
    let is_close = |(first, second): (&f32, &f32)| (first - second).abs() < PRECISION;
    first.iter().zip(second).all(|(first, second)| {
        first.len() == second.len() && first.iter().zip(second).all(is_close)
    })
}

/// Returns a table that can be the original table of an image. A linear table
/// without a correction of the colors replaces a dark or an invalid one. A visible
/// image is more important than its exact colors.
fn usable(table: Table) -> Table {
    let is_finite = table.iter().flatten().all(|value| value.is_finite());
    let maximum = table.iter().flatten().copied().fold(0., f32::max);
    if is_finite && maximum >= MINIMUM_MAXIMUM {
        return table;
    }
    log::warn!("A color table with the maximum {maximum} is not usable");
    table.map(|values| {
        let last = values.len().saturating_sub(1);
        let distance = |index| (last - index) as f32 / last.max(1) as f32;
        (0..values.len())
            .map(|index| 1. - distance(index))
            .collect()
    })
}

/// The functions of macOS that change the light of an image. The tests replace
/// them, because a test must not change the displays of the user.
trait Light {
    /// Returns the current table of a display. Returns `None` if the display is not
    /// connected or has no table.
    fn table(&self, display: CGDirectDisplayID) -> Option<Table>;
    /// Returns whether macOS accepted the table.
    fn set_table(&self, display: CGDirectDisplayID, table: &Table) -> bool;
    /// Restores the images of all displays with their current color profiles.
    fn restore_all(&self);
}

/// The displays of this Mac.
struct ThisMac;

impl Light for ThisMac {
    fn table(&self, display: CGDirectDisplayID) -> Option<Table> {
        let capacity = CGDisplayGammaTableCapacity(display);
        let mut table = [(); 3].map(|()| vec![0.; capacity as usize]);
        let [red, green, blue] = &mut table;
        let mut count = 0;
        // SAFETY: Each vector has space for the number of values in the second
        // argument. All pointers are valid during the call.
        let error = unsafe {
            CGGetDisplayTransferByTable(
                display,
                capacity,
                red.as_mut_ptr(),
                green.as_mut_ptr(),
                blue.as_mut_ptr(),
                &raw mut count,
            )
        };
        if error != CGError::Success || count == 0 {
            return None;
        }
        for values in &mut table {
            values.truncate(count as usize);
        }
        Some(table)
    }

    fn set_table(&self, display: CGDirectDisplayID, table: &Table) -> bool {
        let [red, green, blue] = table;
        let count = red.len().min(green.len()).min(blue.len());
        // SAFETY: Each vector contains at least the number of values in the second
        // argument. All pointers are valid during the call.
        let error = unsafe {
            CGSetDisplayTransferByTable(
                display,
                count as u32,
                red.as_ptr(),
                green.as_ptr(),
                blue.as_ptr(),
            )
        };
        error == CGError::Success
    }

    fn restore_all(&self) {
        CGDisplayRestoreColorSyncSettings();
    }
}

/// A display whose image the app darkens.
#[derive(Clone, Debug, PartialEq)]
struct Darkened {
    /// `None` means that the display is not connected. Another display can have the
    /// earlier identifier now.
    display: Option<CGDirectDisplayID>,
    level: f32,
    /// The table of the image before the app darkened it.
    original: Table,
    profile: Profile,
    /// The table after the last reset, if a report about the profiles caused it. macOS
    /// can reject or change the table of the app, and another reset has no effect.
    settled: Option<Table>,
}

/// What the app knows about the color profile of a darkened image. `rereadings` counts
/// the resets after which the app read its own table instead of the table of macOS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Profile {
    /// The original table belongs to the profile.
    Known,
    /// The app read the original table again, and the image is not dark now. The next
    /// change replaces a table of macOS, which the app knows.
    Restored { rereadings: usize },
    /// The app replaced a table of macOS that it did not read. The user can have
    /// selected another profile, and macOS has not reported it yet.
    Unread { rereadings: usize },
}

impl Darkened {
    /// Returns the current table of the display.
    fn current_table(&self, mac: &impl Light) -> Option<Table> {
        self.display.and_then(|display| mac.table(display))
    }

    /// Returns the table with less light. The colors keep their relation, so the
    /// correction of the color profile stays.
    fn table(&self) -> Table {
        scaled(&self.original, value_of(self.level, MINIMUM_LIGHT))
    }

    /// Returns whether `table` is the table that the app set. It must never become
    /// the original table, because the image would be darker after each reading.
    fn has_set(&self, table: &Table) -> bool {
        is_same_table(&self.table(), table)
    }

    /// Returns what the app knows about the profile after it replaces the current
    /// table of the display. Call the function before the change.
    fn profile_after_change(&self, mac: &impl Light) -> Profile {
        // The original table replaces an unusable table of macOS.
        let is_unknown =
            |table: Table| !self.has_set(&table) && !is_same_table(&usable(table), &self.original);
        let rereadings = match self.profile {
            Profile::Unread { .. } => return self.profile,
            Profile::Known => 0,
            Profile::Restored { rereadings } => rereadings,
        };
        if rereadings < MAXIMUM_REREADINGS && self.current_table(mac).is_some_and(is_unknown) {
            Profile::Unread { rereadings }
        } else {
            Profile::Known
        }
    }

    /// Returns what the app knows about the profile after a reset. `table` is the table
    /// of the display after the reset. macOS can restore the image later.
    fn profile_after_reset(&self, table: &Table) -> Profile {
        match self.profile {
            Profile::Unread { rereadings } if self.has_set(table) => {
                if rereadings < MAXIMUM_REREADINGS {
                    Profile::Unread {
                        rereadings: rereadings + 1,
                    }
                } else {
                    Profile::Restored { rereadings }
                }
            }
            _ => Profile::Restored { rereadings: 0 },
        }
    }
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

/// Removes the identifier of each display that is not connected with it. The display
/// keeps its brightness for its return.
fn disconnect(
    displays: &mut DarkenedDisplays,
    is_connected: impl Fn(&DisplayKey, CGDirectDisplayID) -> bool,
) {
    for (key, darkened) in displays {
        darkened.display = darkened.display.filter(|id| is_connected(key, *id));
    }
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
    let (original, profile) = match displays.get(key) {
        Some(known) if known.display == Some(display) => (
            Some(known.original.clone()),
            known.profile_after_change(mac),
        ),
        // A display that reconnects can get another identifier and another table.
        Some(known) => {
            let table = mac.table(display);
            let original = table.map(|table| original_table(table, known));
            (original, Profile::Known)
        }
        None => {
            // The image can still be dark, for example after a crash of the app.
            restore_images(mac, displays);
            (mac.table(display).map(usable), Profile::Known)
        }
    };
    let Some(original) = original else {
        return false;
    };
    let darkened = Darkened {
        display: Some(display),
        level,
        original,
        profile,
        settled: None,
    };
    let is_accepted = mac.set_table(display, &darkened.table());
    if is_accepted {
        displays.insert(key.clone(), darkened);
    }
    is_accepted
}

/// Returns the original table of an image that the app does not darken now. `table` is
/// its current table, and `known` contains the last values of the display.
fn original_table(table: Table, known: &Darkened) -> Table {
    if known.has_set(&table) {
        known.original.clone()
    } else {
        usable(table)
    }
}

/// Returns whether the original table of an image can be out of date. A
/// disconnected display has no table.
fn needs_reset(mac: &impl Light, displays: &DarkenedDisplays) -> bool {
    displays.values().any(|darkened| {
        let is_settled = |table: &Table| {
            let settled = darkened.settled.as_ref();
            darkened.has_set(table) || settled.is_some_and(|settled| is_same_table(settled, table))
        };
        darkened.current_table(mac).is_some_and(|table| {
            matches!(darkened.profile, Profile::Unread { .. }) || !is_settled(&table)
        })
    })
}

/// Restores the images of all displays, and reads their original tables again. The
/// user can have selected another color profile in the meantime.
///
/// The displays keep their brightness, and the caller sets it again.
fn reset_light(mac: &impl Light, displays: &mut DarkenedDisplays) {
    if displays.is_empty() {
        return;
    }
    mac.restore_all();
    for darkened in displays.values_mut() {
        darkened.settled = None;
        // A disconnected display has no table.
        if let Some(table) = darkened.current_table(mac) {
            darkened.profile = darkened.profile_after_reset(&table);
            darkened.original = original_table(table, darkened);
        }
    }
}

/// Remembers the current tables, although some of them can be other tables than the
/// ones of the app. The next attempt for such a display needs another table.
fn settle(mac: &impl Light, displays: &mut DarkenedDisplays) {
    for darkened in displays.values_mut() {
        darkened.settled = darkened.current_table(mac);
    }
}

/// Restores the image of a display that the app darkened.
///
/// The original table can be out of date, because the user can select another color
/// profile. The function therefore lets macOS restore the image.
fn restore_light(mac: &impl Light, displays: &mut DarkenedDisplays, key: &DisplayKey) {
    if displays.remove(key).is_some() {
        restore_images(mac, displays);
    }
}

/// Restores the images of all displays, and darkens the images of `displays` again.
/// macOS can restore only all images together.
fn restore_images(mac: &impl Light, displays: &mut DarkenedDisplays) {
    for darkened in displays.values_mut() {
        darkened.profile = darkened.profile_after_change(mac);
    }
    mac.restore_all();
    for (key, darkened) in displays {
        let Some(display) = darkened.display else {
            continue;
        };
        if mac.set_table(display, &darkened.table()) {
            darkened.settled = None;
        } else {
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

    /// The tables of the displays, and the tables of their color profiles.
    #[derive(Default)]
    struct FakeMac {
        tables: RefCell<BTreeMap<CGDirectDisplayID, Table>>,
        profiles: RefCell<BTreeMap<CGDirectDisplayID, Table>>,
        restorations: Cell<usize>,
        rejects_changes: Cell<bool>,
        /// Whether macOS changes each table that it accepts.
        alters_changes: Cell<bool>,
        /// Whether the restoration has no effect until the next reading.
        restores_late: Cell<bool>,
        /// The displays whose images the app changed, in the order of the changes.
        changes: RefCell<Vec<CGDirectDisplayID>>,
    }

    impl Light for FakeMac {
        fn table(&self, display: CGDirectDisplayID) -> Option<Table> {
            self.tables.borrow().get(&display).cloned()
        }

        fn set_table(&self, display: CGDirectDisplayID, table: &Table) -> bool {
            let is_accepted =
                !self.rejects_changes.get() && self.tables.borrow().contains_key(&display);
            if is_accepted {
                let light = if self.alters_changes.get() { 0.9 } else { 1. };
                self.tables
                    .borrow_mut()
                    .insert(display, scaled(table, light));
                self.changes.borrow_mut().push(display);
            }
            is_accepted
        }

        fn restore_all(&self) {
            if !self.restores_late.get() {
                self.tables.replace(self.profiles.borrow().clone());
            }
            self.restorations.set(self.restorations.get() + 1);
        }
    }

    impl FakeMac {
        /// Returns a Mac with two displays that have different color profiles.
        fn new() -> Self {
            let mac = Self::default();
            mac.set_profile(1, table(1.));
            mac.set_profile(2, table(0.9));
            mac
        }

        /// macOS also replaces the table of the display.
        fn set_profile(&self, display: CGDirectDisplayID, table: Table) {
            self.profiles.borrow_mut().insert(display, table.clone());
            self.tables.borrow_mut().insert(display, table);
        }

        fn light(&self, display: CGDirectDisplayID) -> [f32; 3] {
            self.table(display).unwrap().map(|values| values[2])
        }
    }

    /// Returns the table of a profile that reduces the blue light.
    fn table(blue: f32) -> Table {
        [vec![0., 0.4, 1.], vec![0., 0.5, 1.], vec![0., 0.3, blue]]
    }

    fn key(name: &str) -> DisplayKey {
        DisplayKey(name.to_owned())
    }

    #[test]
    fn a_dark_image_keeps_the_correction_of_the_profile() {
        let mac = FakeMac::new();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 2, &key("B"), 0.));
        let dark = mac.table(2).unwrap();
        for (dark, original) in dark.iter().flatten().zip(table(0.9).iter().flatten()) {
            assert!((dark - original * MINIMUM_LIGHT).abs() < 1e-6);
        }
        // Each step starts from the original table.
        for level in [0.5, 0.25, 0.75, 0.5] {
            assert!(set_light(&mac, &mut displays, 2, &key("B"), level));
        }
        let light = value_of(0.5, MINIMUM_LIGHT);
        assert_eq!(mac.light(2), [light, light, 0.9 * light]);
        assert!(set_light(&mac, &mut displays, 2, &key("B"), 1.));
        assert_eq!(mac.table(2), Some(table(0.9)));
    }

    #[test]
    fn a_restored_image_does_not_change_the_other_images() {
        let mac = FakeMac::new();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
        assert!(set_light(&mac, &mut displays, 2, &key("B"), 0.));
        let other = mac.table(2);
        mac.changes.take();
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 1.));
        assert_eq!(mac.table(1), Some(table(1.)));
        // macOS restores all images, so the other image needs its table again.
        assert_eq!(mac.table(2), other);
        assert_eq!(mac.changes.take(), [2]);
        assert_eq!(displays.len(), 1);
        assert_eq!(displays[&key("B")].level, 0.);
    }

    #[test]
    fn the_full_brightness_restores_the_current_profile() {
        for rejects_changes in [false, true] {
            let mac = FakeMac::new();
            let mut displays = DarkenedDisplays::new();
            assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
            // macOS has not reported the new profile yet.
            mac.set_profile(1, table(0.6));
            mac.rejects_changes.set(rejects_changes);
            assert!(set_light(&mac, &mut displays, 1, &key("A"), 1.));
            assert_eq!(mac.table(1), Some(table(0.6)));
            assert!(displays.is_empty());
        }
    }

    #[test]
    fn the_first_change_starts_from_the_table_of_macos() {
        let mac = FakeMac::new();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 2, &key("B"), 0.5));
        let other = mac.table(2);
        // An earlier instance of the app left a dark image.
        mac.tables.borrow_mut().insert(1, scaled(&table(1.), 0.7));
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
        let light = value_of(0.5, MINIMUM_LIGHT);
        assert_eq!(mac.table(1), Some(scaled(&table(1.), light)));
        assert_eq!(mac.table(2), other);
    }

    #[test]
    fn an_unusable_table_never_becomes_the_original_table() {
        let linear = || [(); 3].map(|()| vec![0., 0.5, 1.]);
        let with_value = |value| [vec![0., 0.5, 1.], vec![0., 0.5, 1.], vec![0., value, 1.]];
        let unusable = [
            scaled(&linear(), 0.),
            scaled(&linear(), 0.49),
            with_value(f32::NAN),
            with_value(f32::INFINITY),
        ];
        for unusable in unusable {
            assert_eq!(usable(unusable.clone()), linear(), "{unusable:?}");
            let mac = FakeMac::new();
            mac.set_profile(1, unusable.clone());
            let mut displays = DarkenedDisplays::new();
            assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
            let light = value_of(0.5, MINIMUM_LIGHT);
            assert_eq!(mac.light(1), [light; 3]);

            // The table of macOS becomes unusable after the first change.
            mac.set_profile(2, table(0.9));
            assert!(set_light(&mac, &mut displays, 2, &key("B"), 0.5));
            mac.set_profile(2, unusable);
            reset_light(&mac, &mut displays);
            assert!(set_light(&mac, &mut displays, 2, &key("B"), 0.5));
            assert_eq!(mac.light(2), [light; 3]);
        }
        for usable_table in [table(0.), scaled(&linear(), 0.5)] {
            assert_eq!(usable(usable_table.clone()), usable_table);
        }
        // A table with one value contains only the brightest one.
        assert_eq!(
            usable([vec![0.], vec![0.], vec![0.]]),
            [(); 3].map(|()| vec![1.])
        );
    }

    #[test]
    fn an_image_with_the_table_of_the_app_needs_no_reset() {
        let mac = FakeMac::new();
        let mut displays = DarkenedDisplays::new();
        assert!(!needs_reset(&mac, &displays));
        for (display, name) in [(1, "A"), (2, "B")] {
            assert!(set_light(&mac, &mut displays, display, &key(name), 0.5));
        }
        assert!(!needs_reset(&mac, &displays));
        // The table of macOS replaces the table of the app.
        mac.set_profile(2, table(0.6));
        assert!(needs_reset(&mac, &displays));
        reset_light(&mac, &mut displays);
        for (display, name) in [(1, "A"), (2, "B")] {
            assert!(set_light(&mac, &mut displays, display, &key(name), 0.5));
        }
        // The reset can cause another report, which must not cause another reset.
        assert!(!needs_reset(&mac, &displays));
        // A disconnected display has no table.
        mac.tables.borrow_mut().remove(&2);
        assert!(!needs_reset(&mac, &displays));
    }

    /// Restores the images, and darkens the image of the display A again.
    fn reset(mac: &FakeMac, displays: &mut DarkenedDisplays) {
        reset_light(mac, displays);
        let level = displays[&key("A")].level;
        set_light(mac, displays, 1, &key("A"), level);
    }

    /// Does the same as the app after a report about the profiles. Returns whether the
    /// app restored the images.
    fn check(mac: &FakeMac, displays: &mut DarkenedDisplays) -> bool {
        let has_to_reset = needs_reset(mac, displays);
        if has_to_reset {
            reset(mac, displays);
            settle(mac, displays);
        }
        has_to_reset
    }

    #[test]
    fn a_display_without_the_table_of_the_app_gets_one_reset() {
        for is_rejected in [true, false] {
            let mac = FakeMac::new();
            let mut displays = DarkenedDisplays::new();
            assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
            mac.rejects_changes.set(is_rejected);
            mac.alters_changes.set(!is_rejected);
            for blue in [0.6, 0.7] {
                // Each new profile starts another attempt.
                mac.set_profile(1, table(blue));
                let checks = [(); 5].map(|()| check(&mac, &mut displays));
                assert_eq!(checks, [true, false, false, false, false]);
            }
            // The Mac wakes up, and macOS accepts no table yet.
            reset(&mac, &mut displays);
            assert!(check(&mac, &mut displays));
            assert!(!check(&mac, &mut displays));
        }
    }

    #[test]
    fn a_later_success_ends_the_acceptance_of_another_table() {
        let mac = FakeMac::new();
        mac.set_profile(3, table(0.8));
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
        mac.set_profile(1, table(0.6));
        mac.rejects_changes.set(true);
        assert!(check(&mac, &mut displays));
        mac.rejects_changes.set(false);
        // The change of another image also darkens the first one again.
        assert!(set_light(&mac, &mut displays, 3, &key("C"), 0.5));
        assert!(!needs_reset(&mac, &displays));
        mac.set_profile(1, table(0.6));
        assert!(needs_reset(&mac, &displays));
    }

    #[test]
    fn a_change_before_the_report_does_not_hide_the_new_profile() {
        type Change = fn(&FakeMac, &mut DarkenedDisplays);
        let changes: [Change; 3] = [
            |mac, displays| assert!(set_light(mac, displays, 1, &key("A"), 0.25)),
            // Both changes restore all images, and then darken the first one again.
            |mac, displays| assert!(set_light(mac, displays, 2, &key("B"), 1.)),
            |mac, displays| assert!(set_light(mac, displays, 3, &key("C"), 0.5)),
        ];
        for change in changes {
            let mac = FakeMac::new();
            mac.set_profile(3, table(0.8));
            let mut displays = DarkenedDisplays::new();
            assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
            assert!(set_light(&mac, &mut displays, 2, &key("B"), 0.5));
            mac.set_profile(1, table(0.6));
            change(&mac, &mut displays);
            // Another change does not hide it either.
            assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
            assert!(needs_reset(&mac, &displays));
            reset_light(&mac, &mut displays);
            assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
            let light = value_of(0.5, MINIMUM_LIGHT);
            assert_eq!(mac.light(1), [light, light, 0.6 * light]);
        }
    }

    #[test]
    fn a_late_restoration_does_not_hide_the_new_profile() {
        let mac = FakeMac::new();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
        mac.set_profile(1, table(0.6));
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.25));
        // The app reads its own table after the restoration.
        mac.restores_late.set(true);
        assert!(check(&mac, &mut displays));
        mac.restores_late.set(false);
        assert!(check(&mac, &mut displays));
        let light = value_of(0.25, MINIMUM_LIGHT);
        assert_eq!(mac.light(1), [light, light, 0.6 * light]);
        assert!(!check(&mac, &mut displays));
    }

    #[test]
    fn late_restorations_do_not_cause_endless_resets() {
        for arrives_before_change in [false, true] {
            let mac = FakeMac::new();
            let mut displays = DarkenedDisplays::new();
            assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
            mac.set_profile(1, table(0.6));
            assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.25));
            mac.restores_late.set(true);
            let mut resets = 0;
            while needs_reset(&mac, &displays) {
                resets += 1;
                assert!(resets < 100, "the resets do not end");
                reset_light(&mac, &mut displays);
                if arrives_before_change {
                    mac.set_profile(1, table(0.6));
                }
                assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.25));
                settle(&mac, &mut displays);
            }
            assert_eq!(resets, 1 + MAXIMUM_REREADINGS);
        }
    }

    #[test]
    fn a_rejected_change_after_a_reset_does_not_hide_the_new_profile() {
        type Change = fn(&FakeMac, &mut DarkenedDisplays);
        let changes: [Change; 2] = [
            |mac, displays| assert!(set_light(mac, displays, 1, &key("A"), 0.25)),
            |mac, displays| assert!(set_light(mac, displays, 2, &key("B"), 0.5)),
        ];
        for change in changes {
            let mac = FakeMac::new();
            let mut displays = DarkenedDisplays::new();
            assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
            mac.set_profile(1, table(0.8));
            mac.rejects_changes.set(true);
            assert!(check(&mac, &mut displays));
            mac.rejects_changes.set(false);
            // macOS has not reported the next profile yet.
            mac.set_profile(1, table(0.6));
            change(&mac, &mut displays);
            assert!(check(&mac, &mut displays));
            let light = value_of(displays[&key("A")].level, MINIMUM_LIGHT);
            assert_eq!(mac.light(1), [light, light, 0.6 * light]);
            assert!(!check(&mac, &mut displays));
        }
    }

    #[test]
    fn an_unusable_table_causes_no_endless_resets() {
        let mac = FakeMac::new();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
        mac.set_profile(1, scaled(&table(1.), 0.3));
        assert!(check(&mac, &mut displays));
        assert!(!check(&mac, &mut displays));
    }

    #[test]
    fn the_app_recognizes_a_rounded_table() {
        const STEPS: f32 = 255.;
        let mac = FakeMac::new();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.3));
        let round = |value: &f32| (value * STEPS).floor() / STEPS;
        let rounded = mac.table(1).unwrap();
        let rounded = rounded.map(|values| values.iter().map(round).collect());
        mac.tables.borrow_mut().insert(1, rounded);
        assert!(!needs_reset(&mac, &displays));
    }

    #[test]
    fn a_new_profile_replaces_the_original_table() {
        let mac = FakeMac::new();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
        assert!(set_light(&mac, &mut displays, 2, &key("B"), 0.5));
        mac.set_profile(1, table(0.6));
        reset_light(&mac, &mut displays);
        // The caller darkens the images again.
        assert_eq!(mac.table(2), Some(table(0.9)));
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
        let light = value_of(0.5, MINIMUM_LIGHT);
        assert_eq!(mac.light(1), [light, light, 0.6 * light]);
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 1.));
        assert_eq!(mac.table(1), Some(table(0.6)));
    }

    #[test]
    fn a_dark_table_never_becomes_the_original_table() {
        let mac = FakeMac::new();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
        let dark = mac.table(1);
        mac.restores_late.set(true);
        for _ in 0..3 {
            reset_light(&mac, &mut displays);
            assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
            assert_eq!(mac.table(1), dark);
        }
        // The same display has another identifier, and macOS kept its table.
        mac.tables.borrow_mut().insert(7, dark.clone().unwrap());
        assert!(set_light(&mac, &mut displays, 7, &key("A"), 0.5));
        assert_eq!(mac.table(7), dark);
    }

    #[test]
    fn a_display_that_returns_has_its_own_table() {
        let mac = FakeMac::new();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 0.5));
        mac.tables.borrow_mut().remove(&1);
        mac.profiles.borrow_mut().remove(&1);
        mac.set_profile(9, table(0.6));
        reset_light(&mac, &mut displays);
        assert!(set_light(&mac, &mut displays, 9, &key("A"), 0.5));
        let light = value_of(0.5, MINIMUM_LIGHT);
        assert_eq!(mac.light(9), [light, light, 0.6 * light]);
    }

    /// Darkens the image of the display A. Then replaces the display with the display
    /// B, which gets the same identifier.
    fn replace_dark_display() -> (FakeMac, DarkenedDisplays) {
        let mac = FakeMac::new();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 2, &key("A"), 0.5));
        mac.set_profile(2, table(1.));
        disconnect(&mut displays, |name, _| *name != key("A"));
        reset_light(&mac, &mut displays);
        (mac, displays)
    }

    #[test]
    fn a_reused_identifier_does_not_change_the_original_table() {
        let (mac, mut displays) = replace_dark_display();
        assert!(set_light(&mac, &mut displays, 2, &key("B"), 0.5));
        assert_eq!(displays[&key("B")].original, table(1.));
        assert_eq!(mac.light(2), [value_of(0.5, MINIMUM_LIGHT); 3]);
        assert!(!needs_reset(&mac, &displays));
    }

    #[test]
    fn a_display_with_a_reused_identifier_returns_to_the_full_brightness() {
        let (mac, mut displays) = replace_dark_display();
        assert!(set_light(&mac, &mut displays, 2, &key("B"), 0.5));
        assert!(set_light(&mac, &mut displays, 2, &key("B"), 1.));
        assert_eq!(mac.table(2), Some(table(1.)));
    }

    #[test]
    fn the_dimming_of_a_display_does_not_darken_a_reused_identifier() {
        let (mac, mut displays) = replace_dark_display();
        assert!(set_light(&mac, &mut displays, 1, &key("C"), 0.5));
        assert_eq!(mac.table(2), Some(table(1.)));
        // The display A keeps its brightness for its return.
        assert_eq!(displays[&key("A")].level, 0.5);
        mac.set_profile(7, table(0.6));
        disconnect(&mut displays, |name, id| {
            [(key("A"), 7), (key("C"), 1)].contains(&(name.clone(), id))
        });
        assert!(set_light(&mac, &mut displays, 7, &key("A"), 0.5));
        let light = value_of(0.5, MINIMUM_LIGHT);
        assert_eq!(mac.light(7), [light, light, 0.6 * light]);
    }

    #[test]
    fn an_original_image_needs_no_restoration() {
        let mac = FakeMac::new();
        let mut displays = DarkenedDisplays::new();
        assert!(set_light(&mac, &mut displays, 1, &key("A"), 1.));
        reset_light(&mac, &mut displays);
        assert_eq!(mac.restorations.get(), 0);
    }

    #[test]
    fn a_rejected_change_keeps_the_brightness() {
        let mac = FakeMac::new();
        mac.rejects_changes.set(true);
        let mut displays = DarkenedDisplays::new();
        assert!(!set_light(&mac, &mut displays, 1, &key("A"), 0.5));
        // macOS reports no table for an unknown display.
        assert!(!set_light(&mac, &mut displays, 5, &key("C"), 0.5));
        assert!(displays.is_empty());
    }

    /// The test only reads the tables. The Mac can have no display.
    #[test]
    fn each_connected_display_has_a_complete_table() {
        for display in crate::displays::online_displays().unwrap() {
            if let Some(table) = ThisMac.table(display) {
                let lengths = table.map(|values| values.len());
                assert!(lengths[0] > 1);
                assert_eq!(lengths, [lengths[0]; 3]);
            }
        }
    }

    #[test]
    fn an_unknown_display_has_no_backlight() {
        let services = DisplayServices::get();
        assert!(
            services.is_none_or(|services| services.backlight(CGDirectDisplayID::MAX).is_none())
        );
    }
}
