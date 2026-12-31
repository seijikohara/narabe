//! Small functions of macOS.

use std::process::Command;

use objc2_app_kit::NSRunningApplication;
use objc2_foundation::{NSBundle, NSComparisonResult, NSLocale};

/// Shows the instance of the app that started before this process.
///
/// Returns whether such an instance exists. The caller must then quit, because
/// two instances cannot use the same shortcuts. An executable outside an app
/// bundle has no identifier and always returns `false`, so developers can run it
/// next to the installed app.
pub fn show_earlier_instance() -> bool {
    let Some(identifier) = NSBundle::mainBundle().bundleIdentifier() else {
        return false;
    };
    let own = NSRunningApplication::currentApplication();
    let is_earlier = |app: &NSRunningApplication| match (app.launchDate(), own.launchDate()) {
        (Some(launch), Some(own_launch)) => {
            launch.compare(&own_launch) == NSComparisonResult::Ascending
        }
        _ => app.processIdentifier() < own.processIdentifier(),
    };
    let earlier = NSRunningApplication::runningApplicationsWithBundleIdentifier(&identifier)
        .iter()
        .find(|app| app.processIdentifier() != own.processIdentifier() && is_earlier(app));
    let Some(earlier) = earlier else {
        return false;
    };
    // macOS tells a running app to show a window when the user opens it again.
    // `NSWorkspace` would open this process instead of the earlier one if both
    // use the same bundle. The command opens the bundle after this process ends.
    let bundle = earlier.bundleURL().and_then(|url| url.path());
    let result = bundle.map(|bundle| {
        Command::new("/usr/bin/open")
            .arg(bundle.to_string())
            .spawn()
    });
    if let Some(Err(error)) = result {
        log::warn!("Cannot show the running app: {error}");
    }
    true
}

/// Returns whether the region of the user has the metric system. The user can
/// select another system in the System Settings.
pub fn uses_metric_system() -> bool {
    NSLocale::currentLocale().usesMetricSystem()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_executable_outside_a_bundle_has_no_earlier_instance() {
        assert!(!show_earlier_instance());
    }
}
