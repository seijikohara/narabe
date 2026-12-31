//! The window with the settings.

use std::{any::Any, collections::BTreeMap, rc::Rc};

use futures_channel::mpsc::unbounded;
use gpui_kit::{
    App, Context, Div, Entity, FocusHandle, Pixels, Render, Role, SharedString, Size, Subscription,
    Task, Window,
    component::{
        ActiveTheme as _, Sizable as _, Theme,
        button::ButtonVariants as _,
        input::{Input, InputEvent, InputState},
        separator::Separator,
    },
    div,
    prelude::*,
    px, size,
};
use narabe_core::Desk;
use narabe_macos::{Error, KeyPress, LoginItemStatus, Shortcut};

use crate::{
    actions::{CloseWindow, OpenWebsite},
    assets::IconName,
    desktop::Desktop,
    login_item::{self, LoginItem, MainApp},
    menu_bar,
    settings::{Command, Settings, ShortcutTarget, change, standard_use},
    theme::follow_appearance,
    ui::{
        components::{
            BUILD, CONTROL_HEIGHT, DISABLED_OPACITY, VERSION, button, control, icon_button, note,
            section_title, switch, tabs, tooltip, window_root,
        },
        confirmation::ANSWER_FIRST,
    },
    windows,
};

pub const SIZE: Size<Pixels> = size(px(560.), px(480.));
const PADDING: Pixels = px(24.);
/// The width of the field for a shortcut.
const SHORTCUT_WIDTH: Pixels = px(132.);
const NAME_WIDTH: Pixels = px(240.);
/// The name of the setting that starts the app at login.
pub(super) const LOGIN_ITEM_NAME: &str = "Start at login";

/// A part of the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    General,
    Shortcuts,
    Desks,
}

impl Tab {
    const ALL: [Self; 3] = [Self::General, Self::Shortcuts, Self::Desks];

    const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Shortcuts => "Shortcuts",
            Self::Desks => "Desks",
        }
    }
}

/// Waits for the new shortcut of a command or of a desk. The menus of the app get
/// the keys again when the value is dropped.
struct Recording {
    target: ShortcutTarget,
    _keys: Box<dyn Any>,
    _task: Task<()>,
}

/// The view of the settings.
pub struct Preferences {
    focus: FocusHandle,
    tab: Tab,
    recording: Option<Recording>,
    /// The reason why the last recording did not start.
    recording_error: Option<SharedString>,
    /// The command or the desk that got a shortcut of another one, and the
    /// explanation.
    replacement: Option<(ShortcutTarget, SharedString)>,
    /// The active shortcuts of macOS when the window last read them.
    system_shortcuts: Result<Vec<Shortcut>, Error>,
    /// The fields with the names of the desks.
    names: BTreeMap<u32, Entity<InputState>>,
    /// The desk that the user deletes after another click.
    deleting: Option<u32>,
    pub(super) login_item: Rc<dyn LoginItem>,
    /// The status of the login item when the window last read it.
    pub(super) login_status: LoginItemStatus,
    /// The reason why the last change of the login item failed.
    pub(super) login_error: Option<SharedString>,
    _subscriptions: [Subscription; 5],
}

/// Shows the window with the settings.
pub fn show(cx: &mut App) {
    crate::ui::panel::close(cx);
    windows::show_single("Narabe Settings", SIZE, cx, Preferences::new);
}

impl Preferences {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            focus,
            tab: Tab::General,
            recording: None,
            recording_error: None,
            replacement: None,
            system_shortcuts: Desktop::shared(cx).read(cx).system_shortcuts(),
            names: BTreeMap::new(),
            deleting: None,
            login_status: MainApp.status(),
            login_item: Rc::new(MainApp),
            login_error: None,
            _subscriptions: [
                follow_appearance(window, cx),
                cx.observe_global::<Settings>(|_, cx| cx.notify()),
                cx.observe(&Desktop::shared(cx), |_, _, cx| cx.notify()),
                cx.observe_window_activation(window, |this, window, cx| {
                    if window.is_window_active() {
                        this.update_login_status(cx);
                        this.update_system_shortcuts(cx);
                    } else {
                        // The shortcuts must work in the other apps.
                        this.stop_recording(cx);
                    }
                }),
                // The shortcuts must work again after the window closes.
                cx.on_release(|this, cx| {
                    if this.recording.take().is_some() {
                        menu_bar::resume_shortcuts(cx);
                    }
                }),
            ],
        }
    }

    pub fn show_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        self.tab = tab;
        self.deleting = None;
        self.replacement = None;
        self.recording_error = None;
        cx.notify();
    }

    fn record(&mut self, target: ShortcutTarget, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        self.replacement = None;
        self.recording_error = None;
        self.focus.focus(window, cx);
        let (sender, mut presses) = unbounded();
        match Desktop::shared(cx).read(cx).record_keys(sender) {
            Ok(keys) => {
                let task = cx.spawn(async move |this, cx| {
                    while let Ok(press) = presses.recv().await {
                        // The recording ends with the window.
                        let _ = this.update(cx, |this, cx| this.on_key_press(press, cx));
                    }
                });
                self.recording = Some(Recording {
                    target,
                    _keys: keys,
                    _task: task,
                });
                menu_bar::suspend_shortcuts(cx);
            }
            Err(error) => self.recording_error = Some(error.to_string().into()),
        }
        cx.notify();
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_some() {
            menu_bar::resume_shortcuts(cx);
            cx.notify();
        }
    }

    /// Ends the innermost activity, or closes the window. During a recording, the user
    /// selects the menu item with the pointer.
    fn on_close(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording.is_some() {
            self.stop_recording(cx);
        } else if self.deleting.take().is_some() {
            cx.notify();
        } else {
            window.remove_window();
        }
    }

    fn on_key_press(&mut self, press: KeyPress, cx: &mut Context<Self>) {
        match press {
            KeyPress::Cancel => self.stop_recording(cx),
            KeyPress::Remove => self.finish_recording(None, cx),
            KeyPress::Shortcut(shortcut) => self.finish_recording(Some(shortcut), cx),
            KeyPress::Other => {}
        }
    }

    /// Saves the new shortcut, and explains which command loses it.
    fn finish_recording(&mut self, shortcut: Option<Shortcut>, cx: &mut Context<Self>) {
        let Some(Recording { target, .. }) = self.recording.take() else {
            return;
        };
        let settings = cx.global::<Settings>();
        self.replacement = shortcut.and_then(|shortcut| {
            let other = settings.target(shortcut).filter(|other| *other != target)?;
            let text = format!(
                "{} has no shortcut now, because it had {}.",
                settings.target_name(other),
                shortcut.label()
            );
            Some((target, text.into()))
        });
        change(cx, |settings| settings.set_shortcut(target, shortcut));
        menu_bar::resume_shortcuts(cx);
        cx.notify();
    }

    /// Reads the status of the login item again. The user can change it in the
    /// System Settings.
    pub(super) fn update_login_status(&mut self, cx: &mut Context<Self>) {
        self.login_status = self.login_item.status();
        cx.notify();
    }

    /// Reads the shortcuts of macOS again. The user can change them in the System
    /// Settings.
    pub(super) fn update_system_shortcuts(&mut self, cx: &mut Context<Self>) {
        self.system_shortcuts = Desktop::shared(cx).read(cx).system_shortcuts();
        cx.notify();
    }

    /// Explains that macOS uses a shortcut, and where the user can change it.
    pub(super) fn conflict(&self, shortcut: Shortcut) -> Option<String> {
        let is_used = self
            .system_shortcuts
            .as_ref()
            .is_ok_and(|shortcuts| shortcuts.contains(&shortcut));
        is_used.then(|| {
            let effect = standard_use(shortcut)
                .map(|effect| format!(", by default for {effect}"))
                .unwrap_or_default();
            format!(
                "macOS uses {}{effect}. Choose other keys, or change the shortcut in System \
                 Settings > Keyboard > Keyboard Shortcuts.",
                shortcut.label()
            )
        })
    }

    fn change_login_item(&mut self, is_enabled: bool, cx: &mut Context<Self>) {
        self.login_error = login_item::change(&*self.login_item, is_enabled)
            .err()
            .map(|error| error.to_string().into());
        self.update_login_status(cx);
    }

    /// Creates the fields for new desks, and removes the ones of deleted desks.
    fn update_names(&mut self, desks: &[Desk], window: &mut Window, cx: &mut Context<Self>) {
        self.names
            .retain(|id, _| desks.iter().any(|desk| desk.id == *id));
        for desk in desks {
            if self.names.contains_key(&desk.id) {
                continue;
            }
            let id = desk.id;
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Name")
                    .default_value(desk.name.clone())
            });
            cx.subscribe(&input, move |_, input, event, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let name = input.read(cx).value().trim().to_owned();
                if is_valid_name(&name, id, cx.global::<Settings>()) {
                    change(cx, |settings| {
                        if let Some(desk) = settings.desks.iter_mut().find(|desk| desk.id == id) {
                            desk.name = name;
                        }
                    });
                }
                cx.notify();
            })
            .detach();
            self.names.insert(id, input);
        }
    }

    fn general(&self, settings: &Settings, theme: &Theme, cx: &Context<Self>) -> Div {
        let preferences = cx.weak_entity();
        let login = switch(
            LOGIN_ITEM_NAME,
            self.login_status == LoginItemStatus::On,
            cx,
            move |is_enabled, _, cx| {
                // The window exists while the user clicks on it.
                let _ = preferences.update(cx, |this, cx| this.change_login_item(is_enabled, cx));
            },
        );
        let login_note = match (&self.login_error, self.login_status) {
            (Some(error), _) => Some(note(error.clone(), cx).text_color(theme.danger)),
            (None, LoginItemStatus::Blocked) => Some(note(
                "macOS blocks the start. Turn the switch on, and allow Narabe in the System \
                 Settings.",
                cx,
            )),
            (None, LoginItemStatus::Off | LoginItemStatus::On) => None,
        };
        // Without the question, a change is permanent. The user must first answer the
        // question about the current one.
        let has_trial = Desktop::shared(cx).read(cx).trial().is_some();
        let asks = switch(
            "Ask before keeping a change",
            settings.asks_before_keeping,
            cx,
            move |is_on, _, cx| {
                if !has_trial {
                    change(cx, |settings| settings.asks_before_keeping = is_on);
                }
            },
        )
        .when(has_trial, |this| this.opacity(DISABLED_OPACITY));
        let asks_note = if has_trial {
            ANSWER_FIRST
        } else if settings.asks_before_keeping {
            "Without an answer, Narabe restores the earlier arrangement after 15 seconds."
        } else {
            "Narabe keeps each change immediately. A display that shows no image stays dark."
        };
        let applies_desk = switch(
            "Apply the desk when Narabe starts",
            settings.applies_desk_at_start,
            cx,
            |is_on, _, cx| change(cx, |settings| settings.applies_desk_at_start = is_on),
        );
        let applies_desk_note = "Narabe selects the same desk as when you connect the displays.";
        let version = match BUILD {
            Some(build) => format!("Narabe {VERSION} ({build})"),
            None => format!("Narabe {VERSION}"),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .gap_4()
            .child(div().child(login).children(login_note))
            .child(div().child(asks).child(note(asks_note, cx)))
            .child(div().child(applies_desk).child(note(applies_desk_note, cx)))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(note(version, cx))
                    .child(button("website", "Narabe on GitHub").outline().on_click(
                        |_, window, cx| {
                            window.dispatch_action(Box::new(OpenWebsite), cx);
                        },
                    )),
            )
    }

    fn shortcuts(&self, settings: &Settings, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let commands: Vec<_> = Command::ALL
            .into_iter()
            .map(|command| {
                let shortcut = settings.shortcuts.get(&command);
                let target = ShortcutTarget::Command(command);
                self.shortcut_row(target, command.label().into(), shortcut, theme, cx)
            })
            .collect();
        let desks: Vec<_> = settings
            .desks
            .iter()
            .map(|desk| {
                let (target, name) = (ShortcutTarget::Desk(desk.id), desk.name.clone());
                self.shortcut_row(target, name.into(), desk.shortcut.as_ref(), theme, cx)
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(section_title("Commands"))
            .children(commands)
            .child(section_title("Desks").pt_4())
            .when(desks.is_empty(), |this| {
                this.child(note(
                    "Save an arrangement as a desk in the panel. Its shortcut appears here.",
                    cx,
                ))
            })
            .children(desks)
            .child(
                note(
                    "Click a shortcut, and press the new keys. Delete removes it. Esc cancels.",
                    cx,
                )
                .pt_4(),
            )
            .children(self.recording_error.clone().map(|error| {
                note(error, cx)
                    .debug_selector(|| "recording error".to_owned())
                    .text_color(theme.danger)
            }))
            .children(self.system_shortcuts.as_ref().err().map(|error| {
                let text = format!("{error}. Narabe cannot find shortcuts that macOS also uses.");
                note(text, cx)
                    .debug_selector(|| "unknown shortcuts".to_owned())
                    .text_color(theme.danger)
            }))
    }

    fn shortcut_row(
        &self,
        target: ShortcutTarget,
        label: SharedString,
        shortcut: Option<&String>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut recording = self.recording.iter();
        let is_recording = recording.any(|recording| recording.target == target);
        let shortcut: Option<Shortcut> = shortcut.and_then(|text| text.parse().ok());
        let text = match (is_recording, shortcut) {
            (true, _) => "Press the keys".to_owned(),
            (false, Some(shortcut)) => shortcut.label(),
            (false, None) => "None".to_owned(),
        };
        let has_value = is_recording || shortcut.is_some();
        let conflict = shortcut
            .and_then(|shortcut| self.conflict(shortcut))
            .filter(|_| !is_recording);
        let replacement = self
            .replacement
            .as_ref()
            .filter(|(other, _)| *other == target)
            .map(|(_, text)| text.clone());
        let hover = theme.accent;
        let id = match target {
            ShortcutTarget::Command(command) => ("command", command as usize),
            ShortcutTarget::Desk(id) => ("desk", id as usize),
        };
        let field = control(id, Role::Button, format!("Shortcut for {label}"), cx)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(SHORTCUT_WIDTH)
            .h(CONTROL_HEIGHT)
            .rounded(px(6.))
            .bg(theme.secondary)
            .when(!has_value, |this| this.text_color(theme.muted_foreground))
            .hover(move |style| style.bg(hover))
            .when(is_recording, |this| this.border_color(theme.ring))
            .tooltip(tooltip("Click, and press the new keys"))
            .on_click(cx.listener(move |this, _, window, cx| this.record(target, window, cx)))
            .child(text);
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .min_h(px(32.))
                    .child(div().min_w_0().truncate().child(label))
                    .child(field),
            )
            .children(conflict.map(|text| {
                note(text, cx)
                    .debug_selector(|| "conflict".to_owned())
                    .text_color(theme.danger)
            }))
            .children(replacement.map(|text| note(text, cx)))
    }

    fn desks(&self, settings: &Settings, theme: &Theme, cx: &mut Context<Self>) -> Div {
        if settings.desks.is_empty() {
            return div()
                .flex()
                .flex_col()
                .gap_1()
                .child(section_title("No desks yet"))
                .child(note(
                    "Arrange your displays in the panel, and select Save as desk. Narabe restores \
                     the desk when you connect the same displays again.",
                    cx,
                ));
        }
        let last = settings.desks.len() - 1;
        let rows: Vec<_> = settings
            .desks
            .iter()
            .enumerate()
            .map(|(index, desk)| {
                self.desk_row(desk, settings, theme, cx)
                    .when(index < last, |this| {
                        this.child(Separator::horizontal().mt_4())
                    })
            })
            .collect();
        div().flex().flex_col().gap_4().children(rows)
    }

    fn desk_row(
        &self,
        desk: &Desk,
        settings: &Settings,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = desk.id;
        let input = self.names.get(&id);
        let is_name_valid =
            input.is_none_or(|input| is_valid_name(input.read(cx).value().trim(), id, settings));
        let displays: Vec<_> = desk
            .layout
            .placements
            .iter()
            .map(|placement| {
                settings
                    .display_names
                    .get(&placement.key)
                    .map_or("Unknown display", String::as_str)
            })
            .collect();
        let is_deleting = self.deleting == Some(id);
        let delete = icon_button(("delete", id as usize), IconName::Trash, "Delete desk")
            .tooltip("Delete desk")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.deleting = Some(id);
                cx.notify();
            }));
        let cancel = button(("cancel", id as usize), "Cancel")
            .outline()
            .on_click(cx.listener(|this, _, _, cx| {
                this.deleting = None;
                cx.notify();
            }));
        let confirm = button(("confirm", id as usize), "Delete")
            .danger()
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(id) = this.deleting.take() {
                    change(cx, |settings| settings.desks.retain(|desk| desk.id != id));
                }
            }));
        let automatic = switch(
            "Apply when these displays are connected",
            desk.is_automatic,
            cx,
            move |is_on, _, cx| {
                change(cx, |settings| {
                    if let Some(desk) = settings.desks.iter_mut().find(|desk| desk.id == id) {
                        desk.is_automatic = is_on;
                    }
                });
            },
        )
        // Each desk has a switch with the same name.
        .id(("automatic", id as usize));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(NAME_WIDTH).children(
                        input.map(|input| Input::new(input).small().aria_label("Name of the desk")),
                    ))
                    .child(div().flex_1())
                    .map(|this| {
                        if is_deleting {
                            this.child(note("Delete this desk?", cx))
                                .child(cancel)
                                .child(confirm)
                        } else {
                            this.child(delete)
                        }
                    }),
            )
            .when(!is_name_valid, |this| {
                this.child(
                    note("Enter a name that no other desk has.", cx).text_color(theme.danger),
                )
            })
            .child(note(displays.join(", "), cx).py_1())
            .child(automatic)
    }
}

fn is_valid_name(name: &str, id: u32, settings: &Settings) -> bool {
    !name.is_empty() && !settings.has_desk_named(name, Some(id))
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let settings = cx.global::<Settings>().clone();
        self.update_names(&settings.desks, window, cx);
        let content = match self.tab {
            Tab::General => self.general(&settings, &theme, cx),
            Tab::Shortcuts => self.shortcuts(&settings, &theme, cx),
            Tab::Desks => self.desks(&settings, &theme, cx),
        };
        let preferences = cx.weak_entity();
        let tabs = tabs(&Tab::ALL, self.tab, Tab::label, cx, move |tab, _, cx| {
            // The window exists while the user clicks on it.
            let _ = preferences.update(cx, |this, cx| this.show_tab(tab, cx));
        });
        window_root(cx)
            .bg(theme.background)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_close))
            .flex()
            .flex_col()
            .child(div().flex().flex_none().justify_center().py_4().child(tabs))
            .child(
                div()
                    .id(self.tab.label())
                    .role(Role::TabPanel)
                    .aria_label(self.tab.label())
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(PADDING)
                    .pb(PADDING)
                    .child(content),
            )
    }
}
