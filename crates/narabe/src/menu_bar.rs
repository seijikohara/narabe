//! The icon in the menu bar of macOS and the shortcuts that work in every app.

use std::mem;

use futures_channel::mpsc;
use gpui_kit::{App, Global};
use narabe_macos::{HotKeyError, HotKeys, Shortcut, StatusItem, StatusItemEvent};

use crate::{
    desktop::Desktop,
    settings::{self, Settings, ShortcutTarget},
    system::ShortcutRegistry,
    ui::{panel, preferences, toast},
};

/// The icon of macOS for the menu bar.
const SYMBOL: &str = "display.2";

/// A command in the menu that a click with the right button opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    MatchTextSizes,
    ShowSettings,
    Quit,
}

impl Command {
    const ALL: [Self; 3] = [Self::MatchTextSizes, Self::ShowSettings, Self::Quit];

    const fn title(self) -> &'static str {
        match self {
            Self::MatchTextSizes => "Match Text Sizes",
            Self::ShowSettings => "Settings…",
            Self::Quit => "Quit Narabe",
        }
    }

    fn run(self, cx: &mut App) {
        match self {
            Self::MatchTextSizes => run(
                ShortcutTarget::Command(settings::Command::MatchTextSizes),
                cx,
            ),
            Self::ShowSettings => preferences::show(cx),
            Self::Quit => cx.quit(),
        }
    }
}

/// An event from macOS. The handlers run outside the updates of GPUI.
enum Event {
    HotKey(Shortcut),
    Icon(StatusItemEvent),
}

struct MenuBar {
    status: Option<StatusItem>,
    shortcuts: ActiveShortcuts,
}

impl Global for MenuBar {}

/// Adds the icon to the menu bar and registers the shortcuts.
pub fn init(cx: &mut App) {
    let (hot_key_sender, mut events) = mpsc::unbounded();
    let icon_sender = hot_key_sender.clone();
    // The receiver exists until the app quits.
    let hot_keys = HotKeys::new(move |shortcut| {
        let _ = hot_key_sender.unbounded_send(Event::HotKey(shortcut));
    });
    let status = StatusItem::new("Narabe", &Command::ALL.map(Command::title), move |event| {
        let _ = icon_sender.unbounded_send(Event::Icon(event));
    });
    if let Some(status) = &status {
        status.set_symbol(SYMBOL, "Narabe");
    }
    let registry = hot_keys.map(|hot_keys| Box::new(hot_keys) as Box<dyn ShortcutRegistry>);
    let shortcuts = ActiveShortcuts::new(registry);
    cx.set_global(MenuBar { status, shortcuts });
    resume_shortcuts(cx);
    cx.observe_global::<Settings>(|cx| update_shortcuts(cx, ActiveShortcuts::follow))
        .detach();
    cx.spawn(async move |cx| {
        while let Ok(event) = events.recv().await {
            cx.update(|cx| match event {
                Event::HotKey(shortcut) => on_shortcut(shortcut, cx),
                Event::Icon(StatusItemEvent::Click(position)) => panel::toggle(position, cx),
                Event::Icon(StatusItemEvent::Command(index)) => {
                    if let Some(command) = Command::ALL.get(index) {
                        command.run(cx);
                    }
                }
            });
        }
    })
    .detach();
}

/// Opens the panel, for example because the user opened the running app again.
/// The app has no other window that it could show.
pub fn show_panel(cx: &mut App) {
    let position = status(cx).and_then(StatusItem::position);
    match position {
        Some(position) => panel::open(position, cx),
        None => preferences::show(cx),
    }
}

/// Shows the icon as pressed while the panel is open.
pub fn set_highlighted(is_highlighted: bool, cx: &App) {
    if let Some(status) = status(cx) {
        status.set_highlighted(is_highlighted);
    }
}

fn status(cx: &App) -> Option<&StatusItem> {
    cx.try_global::<MenuBar>()?.status.as_ref()
}

fn on_shortcut(shortcut: Shortcut, cx: &mut App) {
    if let Some(target) = cx.global::<Settings>().target(shortcut) {
        run(target, cx);
    }
}

fn run(target: ShortcutTarget, cx: &mut App) {
    let desktop = Desktop::shared(cx);
    match target {
        ShortcutTarget::Command(command) => {
            desktop.update(cx, |desktop, cx| desktop.run(command, cx));
        }
        ShortcutTarget::Desk(id) => {
            let desks = &cx.global::<Settings>().desks;
            let desk = desks.iter().find(|desk| desk.id == id).cloned();
            if let Some(desk) = desk {
                desktop.update(cx, |desktop, cx| desktop.apply_desk(&desk, cx));
            }
        }
    }
}

/// Registers the shortcuts of the settings.
pub fn resume_shortcuts(cx: &mut App) {
    update_shortcuts(cx, ActiveShortcuts::resume);
}

/// Disables the shortcuts while the user records a new one.
pub fn suspend_shortcuts(cx: &mut App) {
    if cx.has_global::<MenuBar>() {
        cx.global_mut::<MenuBar>().shortcuts.suspend();
    }
}

fn update_shortcuts(
    cx: &mut App,
    update: impl FnOnce(&mut ActiveShortcuts, Vec<Shortcut>) -> Option<HotKeyError>,
) {
    if !cx.has_global::<MenuBar>() {
        return;
    }
    let shortcuts = cx.global::<Settings>().all_shortcuts().into_iter();
    let shortcuts = shortcuts.map(|(shortcut, _)| shortcut).collect();
    if let Some(error) = update(&mut cx.global_mut::<MenuBar>().shortcuts, shortcuts) {
        toast::show_error(&error, cx);
    }
}

/// The shortcuts that the app registered. A new registration replaces all of them,
/// so the app registers them only after a change.
struct ActiveShortcuts {
    registry: Option<Box<dyn ShortcutRegistry>>,
    /// The last registered shortcuts. `None` means that the user records a new one.
    registered: Option<Vec<Shortcut>>,
    /// The errors of the last registration. The user knows them already.
    errors: Vec<HotKeyError>,
}

impl ActiveShortcuts {
    fn new(registry: Option<Box<dyn ShortcutRegistry>>) -> Self {
        Self {
            registry,
            registered: Some(Vec::new()),
            errors: Vec::new(),
        }
    }

    /// Follows a change of the settings. Returns an error that the user does not
    /// know yet.
    fn follow(&mut self, shortcuts: Vec<Shortcut>) -> Option<HotKeyError> {
        // The recording registers the shortcuts when it ends.
        self.registered.as_ref()?;
        self.resume(shortcuts)
    }

    /// Registers the shortcuts, also after [`Self::suspend`]. Returns an error that
    /// the user does not know yet.
    fn resume(&mut self, shortcuts: Vec<Shortcut>) -> Option<HotKeyError> {
        if self.registered.as_ref() == Some(&shortcuts) {
            return None;
        }
        let errors = self
            .registry
            .as_mut()
            .map(|registry| registry.replace(shortcuts.clone()))
            .unwrap_or_default();
        self.registered = Some(shortcuts);
        let known = mem::replace(&mut self.errors, errors);
        let mut errors = self.errors.iter();
        errors.find(|error| !known.contains(error)).cloned()
    }

    fn suspend(&mut self) {
        if let Some(registry) = &mut self.registry {
            registry.replace(Vec::new());
        }
        self.registered = None;
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::*;

    /// Another app uses this shortcut.
    const UNAVAILABLE: &str = "⌃⌥⌘U";

    /// The lists that the app registered.
    type Log = Rc<RefCell<Vec<Vec<Shortcut>>>>;

    struct FakeRegistry(Log);

    impl ShortcutRegistry for FakeRegistry {
        fn replace(&mut self, shortcuts: Vec<Shortcut>) -> Vec<HotKeyError> {
            self.0.borrow_mut().push(shortcuts.clone());
            let unavailable = shortcuts
                .into_iter()
                .filter(|shortcut| shortcut.to_string() == UNAVAILABLE);
            unavailable.map(HotKeyError::Unavailable).collect()
        }
    }

    fn active_shortcuts() -> (ActiveShortcuts, Log) {
        let log = Log::default();
        let registry = Box::new(FakeRegistry(log.clone()));
        (ActiveShortcuts::new(Some(registry)), log)
    }

    fn shortcuts(texts: &[&str]) -> Vec<Shortcut> {
        texts.iter().map(|text| text.parse().unwrap()).collect()
    }

    fn unavailable() -> HotKeyError {
        HotKeyError::Unavailable(UNAVAILABLE.parse().unwrap())
    }

    #[test]
    fn other_changes_of_the_settings_register_nothing() {
        let (mut active, log) = active_shortcuts();
        let list = shortcuts(&["⌃⌥⌘M", UNAVAILABLE]);
        assert_eq!(active.follow(list.clone()), Some(unavailable()));
        assert_eq!(active.follow(list.clone()), None);
        assert_eq!(*log.borrow(), [list]);
    }

    #[test]
    fn the_user_sees_an_error_only_once() {
        let (mut active, _) = active_shortcuts();
        let without = shortcuts(&["⌃⌥⌘M"]);
        let with = shortcuts(&["⌃⌥⌘M", UNAVAILABLE]);
        assert_eq!(active.resume(with.clone()), Some(unavailable()));
        assert_eq!(active.resume(shortcuts(&[UNAVAILABLE])), None);
        active.suspend();
        assert_eq!(active.resume(with.clone()), None);
        // The user selects the shortcut again.
        assert_eq!(active.resume(without), None);
        assert_eq!(active.resume(with), Some(unavailable()));
    }

    #[test]
    fn a_change_of_the_settings_does_not_end_a_recording() {
        let (mut active, log) = active_shortcuts();
        let list = shortcuts(&["⌃⌥⌘M"]);
        active.resume(list.clone());
        active.suspend();
        assert_eq!(active.follow(shortcuts(&["⌃⌥⌘L"])), None);
        assert_eq!(*log.borrow(), [list.clone(), Vec::new()]);
        active.resume(list.clone());
        assert_eq!(log.borrow().last(), Some(&list));
    }
}
