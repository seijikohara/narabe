//! The Narabe user interface.
#![allow(
    missing_docs,
    missing_debug_implementations,
    clippy::missing_errors_doc,
    reason = "the library exists only for the app and its tests"
)]

#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;

pub mod actions;
pub mod assets;
pub mod brightness;
pub mod desktop;
pub mod login_item;
pub mod menu_bar;
pub mod popover;
pub mod settings;
pub mod system;
pub mod theme;
pub mod ui;
pub mod windows;

use futures_channel::mpsc;
use gpui::{App, AppContext as _, AsyncApp, Entity, QuitMode};
use narabe_core::Request;
use narabe_macos::{
    BrightnessControl, follow_color_profiles, follow_displays, follow_wake_ups,
    show_earlier_instance,
};

use crate::{
    actions::ShowSettings,
    assets::Assets,
    brightness::Worker,
    desktop::{Desktop, Notice},
    settings::Settings,
    system::ThisMac,
    theme::Theme,
    ui::{confirmation, panel, preferences, toast},
};

/// The message after a start with settings that are not completely readable.
const UNREADABLE_SETTINGS: &str =
    "Some saved settings were not readable. Check your desks and shortcuts";

/// Starts the app. The function returns when the app quits, or immediately if
/// the app already runs.
pub fn run() {
    if show_earlier_instance() {
        return;
    }
    let (sender, urls) = mpsc::unbounded();
    let app = gpui_platform::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::Explicit);
    app.on_open_urls(move |urls| {
        // The receiver exists until the app quits.
        let _ = sender.unbounded_send(urls);
    });
    app.on_reopen(menu_bar::show_panel);
    app.run(|cx: &mut App| {
        cx.set_global(Theme::for_appearance(cx.window_appearance()));
        let (settings, is_complete) = Settings::load();
        cx.set_global(settings);
        actions::init(cx);
        ui::text_input::init(cx);
        cx.on_action(|_: &ShowSettings, cx| preferences::show(cx));
        windows::follow_open_windows(cx);
        let (sender, readings) = mpsc::unbounded();
        let worker = Worker::start(BrightnessControl::new, sender);
        let desktop = cx.new(|cx| Desktop::new(Box::new(ThisMac), worker, readings, cx));
        Desktop::share(desktop.clone(), cx);
        cx.subscribe(&desktop, |_, notice, cx| on_notice(notice, cx))
            .detach();
        menu_bar::init(cx);
        follow_changes(&desktop, cx);
        desktop.update(cx, Desktop::apply_desk_at_start);
        cx.spawn(async move |cx| handle_urls(urls, cx).await)
            .detach();
        if !is_complete {
            toast::show_error(UNREADABLE_SETTINGS, cx);
        } else if !cx.global::<Settings>().knows_icon {
            settings::change(cx, |settings| settings.knows_icon = true);
            toast::show("Narabe is ready. Click the displays in the menu bar", cx);
        }
    });
}

/// An event that can change the displays.
enum DisplayEvent {
    Change,
    WakeUp,
    ColorProfile,
}

/// Reads the displays again after each change that macOS reports, and restores
/// their brightness after the Mac wakes up and after a color profile changes.
fn follow_changes(desktop: &Entity<Desktop>, cx: &mut App) {
    let (sender, mut events) = mpsc::unbounded();
    let (wake_up_sender, profile_sender) = (sender.clone(), sender.clone());
    follow_displays(move || {
        // The receiver exists until the app quits.
        let _ = sender.unbounded_send(DisplayEvent::Change);
    });
    follow_wake_ups(move || {
        let _ = wake_up_sender.unbounded_send(DisplayEvent::WakeUp);
    });
    follow_color_profiles(move || {
        let _ = profile_sender.unbounded_send(DisplayEvent::ColorProfile);
    });
    let desktop = desktop.downgrade();
    cx.spawn(async move |cx| {
        while let Ok(event) = events.recv().await {
            let result = desktop.update(cx, |desktop, cx| match event {
                DisplayEvent::Change => desktop.refresh(cx),
                DisplayEvent::WakeUp => desktop.wake_up(),
                DisplayEvent::ColorProfile => desktop.restore_images(),
            });
            if result.is_err() {
                return;
            }
        }
    })
    .detach();
}

/// Runs the commands of other programs.
async fn handle_urls(mut urls: mpsc::UnboundedReceiver<Vec<String>>, cx: &mut AsyncApp) {
    while let Ok(urls) = urls.recv().await {
        cx.update(|cx| {
            for url in urls {
                let result = Request::from_url(&url)
                    .map_err(|error| error.to_string())
                    .and_then(|request| {
                        Desktop::shared(cx)
                            .update(cx, |desktop, cx| desktop.handle_request(request, cx))
                    });
                if let Err(message) = result {
                    toast::show_error(&message, cx);
                }
            }
        });
    }
}

fn on_notice(notice: &Notice, cx: &mut App) {
    match notice {
        Notice::TrialStarted => {
            panel::close(cx);
            confirmation::update(cx);
        }
        Notice::TrialContinued | Notice::TrialEnded => confirmation::update(cx),
        Notice::Recovered => toast::show("macOS restored the earlier arrangement", cx),
        Notice::Restored(desk) => toast::show(format!("Applied the desk {desk}"), cx),
        Notice::Failed(message) => toast::show_error(message, cx),
    }
}
