//! Functions of macOS without a public interface.
//!
//! The app loads the functions while it runs. If a version of macOS has no such
//! function, the app still starts and uses another method.

use std::{
    ffi::{CStr, c_void},
    ptr::NonNull,
};

/// Returns the address of a function in a framework.
///
/// The framework stays loaded, so the address is always valid.
pub(crate) fn function(framework: &CStr, name: &CStr) -> Option<NonNull<c_void>> {
    // SAFETY: Both arguments are valid strings. The initializers of the frameworks
    // of macOS have no preconditions.
    let address = unsafe {
        let framework = libc::dlopen(framework.as_ptr(), libc::RTLD_LAZY);
        if framework.is_null() {
            return None;
        }
        libc::dlsym(framework, name.as_ptr())
    };
    NonNull::new(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_function_has_no_address() {
        const IO_KIT: &CStr = c"/System/Library/Frameworks/IOKit.framework/IOKit";
        assert!(function(IO_KIT, c"IOObjectRelease").is_some());
        assert!(function(IO_KIT, c"NarabeUnknownFunction").is_none());
        assert!(function(c"/unknown/framework", c"IOObjectRelease").is_none());
    }
}
