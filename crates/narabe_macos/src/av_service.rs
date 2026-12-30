//! The connection to an external display over the I2C bus of its cable.
//!
//! The functions have no public interface. The app `MonitorControl` and the
//! command `m1ddc` use the same functions.

use std::{
    ffi::{CStr, c_void},
    fmt, mem,
    ptr::NonNull,
    sync::OnceLock,
    thread,
    time::Duration,
};

use narabe_core::ddc::{self, Value};
use objc2_core_foundation::{CFAllocator, CFDictionary, CFRetained, CFString, CFType};
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayModelNumber, CGDisplaySerialNumber, CGDisplayVendorNumber,
};
use objc2_io_kit::{
    IOIteratorNext, IOObjectRelease, IORegistryEntryCopyPath, IORegistryEntryCreateCFProperty,
    IOServiceGetMatchingServices, IOServiceMatching, io_object_t, kIOMainPortDefault,
    kIOServicePlane,
};

use crate::private::function;

const IO_KIT: &CStr = c"/System/Library/Frameworks/IOKit.framework/IOKit";
const CORE_DISPLAY: &CStr = c"/System/Library/Frameworks/CoreDisplay.framework/CoreDisplay";
/// The class of the services that connect the Mac with a display.
const SERVICE_CLASS: &CStr = c"DCPAVServiceProxy";

/// The address on the bus at which a display describes itself (EDID).
const DESCRIPTION_ADDRESS: u8 = 0x50;
/// The number of bytes in the first part of the description, which identifies the
/// display.
const DESCRIPTION_LENGTH: usize = 16;

/// The number of times that the app sends a message before it gives up. This
/// value and the times below are the values of `MonitorControl`.
const ATTEMPTS: usize = 5;
/// The number of times that the app sends each message in one attempt. Some
/// displays ignore the first message.
const REPETITIONS: usize = 2;
/// The time before each message. A display needs it to process the last message.
const WRITE_DELAY: Duration = Duration::from_millis(10);
/// The time that a display needs for its reply.
const REPLY_DELAY: Duration = Duration::from_millis(50);
/// The time between two attempts.
const RETRY_DELAY: Duration = Duration::from_millis(20);

type CreateService =
    unsafe extern "C-unwind" fn(Option<&CFAllocator>, io_object_t) -> Option<NonNull<CFType>>;
type Transfer = unsafe extern "C-unwind" fn(&CFType, u32, u32, *mut c_void, u32) -> i32;
type CreateInfo = unsafe extern "C-unwind" fn(CGDirectDisplayID) -> Option<NonNull<CFDictionary>>;

/// The private functions that this module needs.
struct Functions {
    /// Returns a connection that the caller owns.
    create_service: CreateService,
    /// Reads bytes. The arguments are the address on the bus, the address of the
    /// data, the buffer, and its length.
    read: Transfer,
    /// Writes bytes. The arguments are the same as for `read`.
    write: Transfer,
    /// Returns information about a display. The caller owns the result.
    create_info: CreateInfo,
}

impl Functions {
    fn get() -> Option<&'static Self> {
        static FUNCTIONS: OnceLock<Option<Functions>> = OnceLock::new();
        let load = || {
            // SAFETY: The types are the types of the functions in the headers of
            // `m1ddc`.
            Some(unsafe {
                Self {
                    create_service: mem::transmute::<NonNull<c_void>, CreateService>(function(
                        IO_KIT,
                        c"IOAVServiceCreateWithService",
                    )?),
                    read: mem::transmute::<NonNull<c_void>, Transfer>(function(
                        IO_KIT,
                        c"IOAVServiceReadI2C",
                    )?),
                    write: mem::transmute::<NonNull<c_void>, Transfer>(function(
                        IO_KIT,
                        c"IOAVServiceWriteI2C",
                    )?),
                    create_info: mem::transmute::<NonNull<c_void>, CreateInfo>(function(
                        CORE_DISPLAY,
                        c"CoreDisplay_DisplayCreateInfoDictionary",
                    )?),
                }
            })
        };
        FUNCTIONS.get_or_init(load).as_ref()
    }
}

/// The connection to one external display.
pub(crate) struct AvService {
    service: CFRetained<CFType>,
    functions: &'static Functions,
    /// The unit of the display hardware, for example `dispext0`.
    unit: String,
}

// SAFETY: The object is a reference to a service of the kernel and belongs to no
// thread. Core Foundation counts the references atomically. Only one thread uses
// the object at a time, because the type is not `Sync`.
unsafe impl Send for AvService {}

impl fmt::Debug for AvService {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AvService")
            .field("unit", &self.unit)
            .finish_non_exhaustive()
    }
}

impl AvService {
    /// Finds the connection of a display.
    ///
    /// Returns `None` if the result is not certain. The brightness of another
    /// display must never change.
    pub(crate) fn of(display: CGDirectDisplayID) -> Option<Self> {
        let functions = Functions::get()?;
        // SAFETY: The function accepts each number. The caller owns the result.
        let info = unsafe { CFRetained::from_raw((functions.create_info)(display)?) };
        // SAFETY: The keys of the dictionary are strings. The values are objects.
        let info = unsafe { info.cast_unchecked::<CFString, CFType>() };
        let location = info.get(&CFString::from_static_str("IODisplayLocation"))?;
        let location = location.downcast::<CFString>().ok()?.to_string();
        let services = external_services();
        let unit = unit_of_display(&location)?;
        let index = only_service(unit, services.iter().map(|(_, path)| path.as_str()))?;
        // SAFETY: The service is a valid object. The caller owns the result.
        let service = unsafe { (functions.create_service)(None, services[index].0.0) };
        let service = Self {
            // SAFETY: The function returns an object that the caller owns.
            service: unsafe { CFRetained::from_raw(service?) },
            functions,
            unit: unit.to_owned(),
        };
        // The display at the end of the cable confirms the result.
        let expected = Identity::of(display);
        let is_confirmed = attempts().any(|()| service.identity() == Some(expected));
        is_confirmed.then_some(service)
    }

    /// Reads the identity from the display.
    fn identity(&self) -> Option<Identity> {
        Identity::read(&self.read::<DESCRIPTION_LENGTH>(DESCRIPTION_ADDRESS)?)
    }

    /// Requests a value from the display.
    pub(crate) fn value(&self, code: u8) -> Option<Value> {
        let request = ddc::request(code);
        attempts().find_map(|()| {
            if !self.write(&request) {
                return None;
            }
            thread::sleep(REPLY_DELAY);
            let reply = self.read::<{ ddc::REPLY_LENGTH }>(ddc::DISPLAY_ADDRESS)?;
            ddc::read_reply(code, &reply)
        })
    }

    /// Changes a value of the display. Returns whether the bus sent the message.
    /// The display does not confirm the change.
    pub(crate) fn set_value(&self, code: u8, value: u16) -> bool {
        let change = ddc::change(code, value);
        attempts().any(|()| self.write(&change))
    }

    /// Reads bytes from an address on the bus.
    fn read<const LENGTH: usize>(&self, address: u8) -> Option<[u8; LENGTH]> {
        /// The app reads the data from its start.
        const START: u32 = 0;
        let mut bytes = [0; LENGTH];
        // SAFETY: The buffer is valid for its length during the call.
        let result = unsafe {
            (self.functions.read)(
                &self.service,
                u32::from(address),
                START,
                bytes.as_mut_ptr().cast(),
                LENGTH as u32,
            )
        };
        (result == libc::KERN_SUCCESS).then_some(bytes)
    }

    /// Returns whether the bus sent the last repetition.
    fn write(&self, message: &[u8]) -> bool {
        let mut is_sent = false;
        for _ in 0..REPETITIONS {
            thread::sleep(WRITE_DELAY);
            // SAFETY: The function only reads the buffer, which is valid for its
            // length during the call.
            let result = unsafe {
                (self.functions.write)(
                    &self.service,
                    u32::from(ddc::DISPLAY_ADDRESS),
                    u32::from(ddc::HOST_ADDRESS),
                    message.as_ptr().cast_mut().cast(),
                    message.len() as u32,
                )
            };
            is_sent = result == libc::KERN_SUCCESS;
        }
        is_sent
    }
}

/// The numbers that identify a display. Two displays of the same model usually
/// have different serial numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    vendor: u32,
    model: u32,
    serial: u32,
}

impl Identity {
    /// Returns the identity that macOS uses.
    fn of(display: CGDirectDisplayID) -> Self {
        Self {
            vendor: CGDisplayVendorNumber(display),
            model: CGDisplayModelNumber(display),
            serial: CGDisplaySerialNumber(display),
        }
    }

    /// Reads the identity from the start of the description of a display.
    fn read(description: &[u8; DESCRIPTION_LENGTH]) -> Option<Self> {
        const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
        let (header, rest) = description.split_first_chunk()?;
        let (vendor, rest) = rest.split_first_chunk()?;
        let (model, rest) = rest.split_first_chunk()?;
        (*header == HEADER).then_some(Self {
            vendor: u16::from_be_bytes(*vendor).into(),
            model: u16::from_le_bytes(*model).into(),
            serial: u32::from_le_bytes(*rest.first_chunk()?),
        })
    }
}

/// Returns one item for each attempt, and waits between two attempts.
fn attempts() -> impl Iterator<Item = ()> {
    (0..ATTEMPTS).map(|attempt| {
        if attempt > 0 {
            thread::sleep(RETRY_DELAY);
        }
    })
}

/// Returns the unit of the display hardware that draws the image of a display.
///
/// An example of a location is
/// `IOService:/AppleARMPE/arm-io/AppleT602xIO/dispext0@88000000/IOMobileFramebufferShim`.
fn unit_of_display(location: &str) -> Option<&str> {
    let (unit, _) = parent(location)?.split_once('@')?;
    Some(unit)
}

/// Returns the unit of the display hardware that a service belongs to.
///
/// An example of the end of a path is
/// `/dispext0:dcpav-service-epic:0/DCPAVServiceProxy`. The firmware of the
/// display hardware sets the name.
fn unit_of_service(path: &str) -> Option<&str> {
    let (unit, _) = parent(path)?.split_once(':')?;
    Some(unit)
}

/// Returns the name before the last name in a path of the registry.
fn parent(path: &str) -> Option<&str> {
    path.rsplit('/').nth(1)
}

/// Returns the index of the service with this unit. Returns `None` if more than
/// one service has the unit.
fn only_service<'a>(unit: &str, paths: impl Iterator<Item = &'a str>) -> Option<usize> {
    let mut services = paths
        .enumerate()
        .filter(|(_, path)| unit_of_service(path) == Some(unit));
    let (index, _) = services.next()?;
    services.next().is_none().then_some(index)
}

/// An object of the registry. The value owns one reference.
struct RegistryObject(io_object_t);

impl Drop for RegistryObject {
    fn drop(&mut self) {
        IOObjectRelease(self.0);
    }
}

/// Returns the services for external displays and their paths.
fn external_services() -> Vec<(RegistryObject, String)> {
    let mut services = 0;
    // SAFETY: The name is a valid string. The pointer is valid during the call.
    let result = unsafe {
        let matching = IOServiceMatching(SERVICE_CLASS.as_ptr());
        let matching = matching.map(|matching| CFRetained::cast_unchecked(matching));
        IOServiceGetMatchingServices(kIOMainPortDefault, matching, &raw mut services)
    };
    if result != libc::KERN_SUCCESS {
        return Vec::new();
    }
    let services = RegistryObject(services);
    std::iter::from_fn(|| {
        let service = IOIteratorNext(services.0);
        (service != 0).then_some(RegistryObject(service))
    })
    .filter(is_external)
    .filter_map(|service| {
        let path = path(&service)?;
        Some((service, path))
    })
    .collect()
}

fn is_external(service: &RegistryObject) -> bool {
    const NO_OPTIONS: u32 = 0;
    let key = CFString::from_static_str("Location");
    // SAFETY: The service is a valid object.
    let location =
        unsafe { IORegistryEntryCreateCFProperty(service.0, Some(&key), None, NO_OPTIONS) };
    location
        .and_then(|location| location.downcast::<CFString>().ok())
        .is_some_and(|location| location.to_string() == "External")
}

fn path(service: &RegistryObject) -> Option<String> {
    let plane = kIOServicePlane.as_ptr().cast_mut().cast();
    // SAFETY: The service is a valid object. The function reads the name of the
    // plane up to its end and does not change it.
    let path = unsafe { IORegistryEntryCopyPath(service.0, plane) };
    path.map(|path| path.to_string())
}

#[cfg(test)]
mod tests {
    use crate::displays::online_displays;

    use super::*;

    const FIRST_DISPLAY: &str =
        "IOService:/AppleARMPE/arm-io/AppleT602xIO/dispext0@88000000/IOMobileFramebufferShim";
    const SECOND_DISPLAY: &str =
        "IOService:/AppleARMPE/arm-io/AppleT602xIO/dispext1@14000000/IOMobileFramebufferShim";
    const FIRST_SERVICE: &str = "IOService:/AppleARMPE/arm-io/AppleT602xIO/dcpext0@89C00000/\
        RTBuddy(DCPEXT0)/dispext0:dcpav-service-epic:0/DCPAVServiceProxy";
    const SECOND_SERVICE: &str = "IOService:/AppleARMPE/arm-io/AppleT602xIO/dcpext1@15C00000/\
        RTBuddy(DCPEXT1)/dispext1:dcpav-service-epic:0/DCPAVServiceProxy";

    fn service_of(location: &str, services: &[&str]) -> Option<usize> {
        only_service(unit_of_display(location)?, services.iter().copied())
    }

    #[test]
    fn each_display_has_the_service_of_its_unit() {
        // The order of the services in the registry has no meaning.
        for services in [
            [FIRST_SERVICE, SECOND_SERVICE],
            [SECOND_SERVICE, FIRST_SERVICE],
        ] {
            let service = |location| service_of(location, &services).map(|index| services[index]);
            assert_eq!(service(FIRST_DISPLAY), Some(FIRST_SERVICE));
            assert_eq!(service(SECOND_DISPLAY), Some(SECOND_SERVICE));
        }
    }

    #[test]
    fn an_uncertain_service_is_not_used() {
        assert_eq!(service_of(FIRST_DISPLAY, &[SECOND_SERVICE]), None);
        let ambiguous = [FIRST_SERVICE, SECOND_SERVICE, FIRST_SERVICE];
        assert_eq!(service_of(FIRST_DISPLAY, &ambiguous), None);
        // A unit with a longer number is another unit.
        let similar = FIRST_SERVICE.replace("dispext0:", "dispext01:");
        assert_eq!(service_of(FIRST_DISPLAY, &[&similar]), None);
        // A name without a unit gives no information.
        assert_eq!(
            service_of(FIRST_DISPLAY, &["IOService:/DCPAVServiceProxy"]),
            None
        );
        assert_eq!(service_of("", &[FIRST_SERVICE]), None);
    }

    #[test]
    fn a_description_contains_the_identity() {
        let description = [
            0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x41, 0x0C, 0x17, 0xC2, 0xA4, 0x05,
            0x00, 0x00,
        ];
        let identity = Identity {
            vendor: 0x410C,
            model: 0xC217,
            serial: 1444,
        };
        assert_eq!(Identity::read(&description), Some(identity));
        assert_eq!(Identity::read(&[0; DESCRIPTION_LENGTH]), None);
    }

    /// The Mac can have no external display.
    #[test]
    fn two_displays_never_share_a_service() {
        let services = online_displays()
            .unwrap()
            .into_iter()
            .filter_map(AvService::of);
        let mut units: Vec<_> = services.map(|service| service.unit).collect();
        println!("The units of the external displays: {units:?}");
        let services = units.len();
        units.sort_unstable();
        units.dedup();
        assert_eq!(units.len(), services);
    }

    #[test]
    fn an_unknown_display_has_no_service() {
        assert!(AvService::of(CGDirectDisplayID::MAX).is_none());
    }
}
