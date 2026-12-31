//! Small functions of macOS.

use std::process::{self, Command};

use objc2::rc::Retained;
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::{NSBundle, NSComparisonResult, NSDate, NSLocale};

/// Shows the instance of the app that started before this process.
///
/// Returns whether such an instance exists. The caller must then quit, because
/// two instances cannot use the same shortcuts. An executable outside an app
/// bundle has no identifier and always returns `false`, so developers can run it
/// next to the installed app.
pub fn show_earlier_instance() -> bool {
    let Some(earlier) = find_earlier_instance() else {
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

fn find_earlier_instance() -> Option<Retained<NSRunningApplication>> {
    let identifier = NSBundle::mainBundle().bundleIdentifier()?;
    let own_id = i32::try_from(process::id()).ok()?;
    let own_launch = NSRunningApplication::currentApplication().launchDate();
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&identifier)
        .iter()
        .find(|app| {
            app.processIdentifier() != own_id
                && is_earlier(app.launchDate().as_deref(), own_launch.as_deref())
        })
}

/// Returns whether another instance started before this process.
///
/// macOS has no launch date for a process that a shell started, and does not list
/// the process before `NSApplication` exists. An instance in the list is therefore
/// earlier than this process if one of the two dates is missing.
fn is_earlier(launch: Option<&NSDate>, own_launch: Option<&NSDate>) -> bool {
    match (launch, own_launch) {
        (Some(launch), Some(own_launch)) => {
            launch.compare(own_launch) == NSComparisonResult::Ascending
        }
        _ => true,
    }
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

    #[test]
    fn only_one_of_two_instances_is_earlier() {
        let first = NSDate::dateWithTimeIntervalSince1970(1.0);
        let second = NSDate::dateWithTimeIntervalSince1970(2.0);
        assert!(is_earlier(Some(&first), Some(&second)));
        assert!(!is_earlier(Some(&second), Some(&first)));
    }

    #[test]
    fn a_start_in_a_shell_finds_the_running_instance() {
        let date = NSDate::dateWithTimeIntervalSince1970(1.0);
        assert!(is_earlier(Some(&date), None));
        assert!(is_earlier(None, Some(&date)));
        assert!(is_earlier(None, None));
    }
}
