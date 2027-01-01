//! Small functions of macOS.

use objc2_foundation::NSLocale;

/// Returns whether the region of the user has the metric system. The user can
/// select another system in the System Settings.
pub fn uses_metric_system() -> bool {
    NSLocale::currentLocale().usesMetricSystem()
}
