//! The window with the settings.

use std::{any::Any, collections::BTreeMap, rc::Rc};

use futures_channel::mpsc::unbounded;
use gpui_kit::{
    App, Context, Div, Entity, FocusHandle, FontWeight, Pixels, Render, Role, SharedString, Size,
    Stateful, StyleRefinement, Subscription, Task, Window,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle},
        group_box::GroupBoxVariant,
        input::{Input, InputEvent, InputState},
        setting::{
            SettingGroup, SettingItem, SettingPage, Settings as SettingsPages, SettingsState,
        },
        status_bar::StatusBar,
        switch::Switch,
    },
    div,
    prelude::*,
    px, size, text,
};
use narabe_core::Desk;
use narabe_macos::{Error, KeyPress, LoginItemStatus, Shortcut};

#[cfg(any(test, feature = "fixtures"))]
use gpui_kit::component::setting::SelectIndex;

use crate::{
    actions::{CloseWindow, OpenWebsite},
    assets::IconName,
    desktop::Desktop,
    login_item::{self, LoginItem, MainApp},
    menu_bar,
    settings::{Command, Settings, ShortcutTarget, change, standard_use},
    theme::{BODY, TITLE, follow_appearance},
    ui::{
        components::{BUILD, VERSION, button, control_text, icon_button, note, window_root},
        confirmation::ANSWER_FIRST,
    },
    windows,
};

pub const SIZE: Size<Pixels> = size(px(700.), px(550.));
const SIDEBAR_WIDTH: Pixels = px(160.);
/// The width of the field for a shortcut.
const SHORTCUT_WIDTH: Pixels = px(132.);
const NAME_WIDTH: Pixels = px(240.);
/// The opacity of the text of a switch that the user cannot change now.
const DISABLED_OPACITY: f32 = 0.45;
/// The name of the setting that starts the app at login.
pub(super) const LOGIN_ITEM_NAME: &str = "Start at login";

/// A page of the settings, in the order of the list on the left side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Shortcuts,
    Desks,
}

impl Page {
    const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Shortcuts => "Shortcuts",
            Self::Desks => "Desks",
        }
    }

    const fn icon(self) -> IconName {
        match self {
            Self::General => IconName::SlidersHorizontal,
            Self::Shortcuts => IconName::Keyboard,
            Self::Desks => IconName::Monitor,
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
    /// The selected page.
    pages: Entity<SettingsState>,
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
    _subscriptions: [Subscription; 7],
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
        let pages = cx.new(|cx| SettingsState::new(window, cx));
        Self {
            focus,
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
                cx.observe(&pages, |this, _, cx| this.on_page_change(cx)),
                follow_appearance(window, cx),
                cx.observe_global::<Settings>(|_, cx| cx.notify()),
                cx.observe(&Desktop::shared(cx), |_, _, cx| cx.notify()),
                // The button and the name of a desk can disappear.
                cx.on_focus_lost(window, |this, window, cx| this.focus.focus(window, cx)),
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
            pages,
        }
    }

    #[cfg(any(test, feature = "fixtures"))]
    pub fn show_page(&mut self, page: Page, cx: &mut Context<Self>) {
        let index = SelectIndex {
            page_ix: page as usize,
            group_ix: None,
        };
        self.pages
            .update(cx, |pages, cx| pages.set_selected_index(index, cx));
    }

    fn on_page_change(&mut self, cx: &mut Context<Self>) {
        self.stop_recording(cx);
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

    /// Creates a row with the content of the latest state of the window.
    fn row(
        cx: &Context<Self>,
        render: impl Fn(&Self, &mut Context<Self>) -> Div + 'static,
    ) -> SettingItem {
        let preferences = cx.weak_entity();
        SettingItem::render(move |_, _, cx| {
            div().children(
                preferences
                    .update(cx, |this, cx| render(this, cx))
                    // The window exists while it draws the row.
                    .ok(),
            )
        })
    }

    fn general_page(cx: &Context<Self>) -> SettingPage {
        page(Page::General).group(
            SettingGroup::new()
                .item(Self::row(cx, Self::login_item_row))
                .item(Self::row(cx, Self::question_row))
                .item(Self::row(cx, |_, cx| {
                    let is_on = cx.global::<Settings>().applies_desk_at_start;
                    switch_row(
                        "Apply the desk when Narabe starts",
                        is_on,
                        false,
                        |is_on, cx| {
                            change(cx, |settings| settings.applies_desk_at_start = is_on);
                        },
                    )
                    .child(note(
                        "Narabe selects the same desk as when you connect the displays.",
                        cx,
                    ))
                })),
        )
    }

    fn login_item_row(&self, cx: &mut Context<Self>) -> Div {
        let preferences = cx.weak_entity();
        let is_on = self.login_status == LoginItemStatus::On;
        let explanation = match (&self.login_error, self.login_status) {
            (Some(error), _) => Some(note(error.clone(), cx).text_color(cx.theme().danger)),
            (None, LoginItemStatus::Blocked) => Some(note(
                "macOS blocks the start. Turn the switch on, and allow Narabe in the System \
                 Settings.",
                cx,
            )),
            (None, LoginItemStatus::Off | LoginItemStatus::On) => None,
        };
        switch_row(LOGIN_ITEM_NAME, is_on, false, move |is_on, cx| {
            // The window exists while the user clicks on it.
            let _ = preferences.update(cx, |this, cx| this.change_login_item(is_on, cx));
        })
        .children(explanation)
    }

    fn question_row(&self, cx: &mut Context<Self>) -> Div {
        let asks = cx.global::<Settings>().asks_before_keeping;
        // Without the question, a change is permanent. The user must first answer the
        // question about the current one.
        let has_trial = Desktop::shared(cx).read(cx).trial().is_some();
        let explanation = if has_trial {
            ANSWER_FIRST
        } else if asks {
            "Without an answer, Narabe restores the earlier arrangement after 15 seconds."
        } else {
            "Narabe keeps each change immediately. A display that shows no image stays dark."
        };
        switch_row(
            "Ask before keeping a change",
            asks,
            has_trial,
            |is_on, cx| {
                change(cx, |settings| settings.asks_before_keeping = is_on);
            },
        )
        .child(note(explanation, cx))
    }

    fn shortcuts_page(settings: &Settings, cx: &Context<Self>) -> SettingPage {
        let commands = Self::named_group("Commands", cx, |this, cx| {
            let shortcuts = cx.global::<Settings>().shortcuts.clone();
            let rows = Command::ALL.map(|command| {
                let shortcut = shortcuts.get(&command).map(String::as_str);
                let target = ShortcutTarget::Command(command);
                this.shortcut_row(target, command.label().into(), shortcut, cx)
            });
            rows.into()
        });
        let desks = settings.desks.clone();
        let desks = Self::named_group("Desks", cx, move |this, cx| {
            if desks.is_empty() {
                let text = "Save an arrangement as a desk in the panel. Its shortcut appears here.";
                return vec![note(text, cx).id("no desks")];
            }
            let rows = desks.iter().map(|desk| {
                let (target, name) = (ShortcutTarget::Desk(desk.id), desk.name.clone());
                this.shortcut_row(target, name.into(), desk.shortcut.as_deref(), cx)
            });
            rows.collect()
        });
        page(Page::Shortcuts)
            .group(SettingGroup::new().item(Self::row(cx, Self::shortcut_help)))
            .group(commands)
            .group(desks)
    }

    /// Creates a group of rows with a title.
    ///
    /// VoiceOver does not read the title that the library draws, so the element
    /// around the rows has the same name.
    fn named_group(
        title: &'static str,
        cx: &Context<Self>,
        rows: impl Fn(&Self, &mut Context<Self>) -> Vec<Stateful<Div>> + 'static,
    ) -> SettingGroup {
        let content = Self::row(cx, move |this, cx| {
            div().child(
                div()
                    .id(title)
                    .role(Role::Group)
                    .aria_label(title)
                    .flex()
                    .flex_col()
                    .gap_4()
                    .children(rows(this, cx)),
            )
        });
        SettingGroup::new().title(title).item(content)
    }

    /// Explains the recording, and shows the errors that affect all shortcuts.
    fn shortcut_help(&self, cx: &mut Context<Self>) -> Div {
        let danger = cx.theme().danger;
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(note(
                "Click a shortcut, and press the new keys. Delete removes it. Esc cancels.",
                cx,
            ))
            .children(self.recording_error.clone().map(|error| {
                note(error, cx)
                    .debug_selector(|| "recording error".to_owned())
                    .text_color(danger)
            }))
            .children(self.system_shortcuts.as_ref().err().map(|error| {
                let text = format!("{error}. Narabe cannot find shortcuts that macOS also uses.");
                note(text, cx)
                    .debug_selector(|| "unknown shortcuts".to_owned())
                    .text_color(danger)
            }))
    }

    /// Creates a row with a button that records a shortcut.
    ///
    /// The library shows shortcuts but does not record them, so the window reads
    /// the keys.
    fn shortcut_row(
        &self,
        target: ShortcutTarget,
        label: SharedString,
        shortcut: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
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
        let id = match target {
            ShortcutTarget::Command(command) => ("command", command as usize),
            ShortcutTarget::Desk(id) => ("desk", id as usize),
        };
        let theme = cx.theme();
        let (danger, muted) = (theme.danger, theme.muted_foreground);
        let field = Button::new("shortcut")
            .outline()
            .small()
            .w(SHORTCUT_WIDTH)
            .selected(is_recording)
            // VoiceOver does not read the content of the button. The tooltip sets the
            // description.
            .accessibility_label(format!("Shortcut for {label}: {text}"))
            // The tests find the button without its shortcut.
            .debug_selector(|| format!("Shortcut for {label}"))
            .tooltip("Click, and press the new keys")
            .child(control_text(text).when(!has_value, |this| this.text_color(muted)))
            .on_click(cx.listener(move |this, _, window, cx| this.record(target, window, cx)));
        div()
            .id(id)
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(div().min_w_0().truncate().child(text!(label)))
                    .child(field),
            )
            .children(conflict.map(|text| {
                note(text, cx)
                    .debug_selector(|| "conflict".to_owned())
                    .text_color(danger)
            }))
            .children(replacement.map(|text| note(text, cx)))
    }

    fn desks_page(settings: &Settings, cx: &Context<Self>) -> SettingPage {
        if settings.desks.is_empty() {
            return page(Page::Desks)
                .group(SettingGroup::new().item(Self::row(cx, |_, _| div().child(no_desks()))));
        }
        page(Page::Desks).groups(settings.desks.iter().map(|desk| {
            let id = desk.id;
            let row = Self::row(cx, move |this, cx| {
                let settings = cx.global::<Settings>().clone();
                let desk = settings.desks.iter().find(|desk| desk.id == id);
                div().children(desk.map(|desk| this.desk_row(desk, &settings, cx)))
            });
            // The keyboard focus stays in the row when another desk disappears.
            SettingGroup::new()
                .variant(GroupBoxVariant::Outline)
                .item(row.id(("desk", id as usize)))
        }))
    }

    fn desk_row(&self, desk: &Desk, settings: &Settings, cx: &mut Context<Self>) -> Div {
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
        let automatic = switch_row(
            "Apply when these displays are connected",
            desk.is_automatic,
            false,
            move |is_on, cx| {
                change(cx, |settings| {
                    if let Some(desk) = settings.desks.iter_mut().find(|desk| desk.id == id) {
                        desk.is_automatic = is_on;
                    }
                });
            },
        );
        let danger = cx.theme().danger;
        div()
            .flex()
            .flex_col()
            .gap_2()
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
                this.child(note("Enter a name that no other desk has.", cx).text_color(danger))
            })
            .child(note(displays.join(", "), cx))
            .child(automatic)
    }
}

/// Creates a page without the button that resets it.
fn page(page: Page) -> SettingPage {
    SettingPage::new(page.label())
        .icon(Icon::new(page.icon()))
        .resettable(false)
        .header_style(
            &StyleRefinement::default()
                .text_size(TITLE)
                .font_weight(FontWeight::SEMIBOLD),
        )
}

/// Creates a row with a switch. A click on the text also changes the switch.
///
/// The switch rows of the library react only to clicks on the switch.
fn switch_row(
    label: &'static str,
    is_on: bool,
    is_disabled: bool,
    on_change: impl Fn(bool, &mut App) + Clone + 'static,
) -> Div {
    let on_click = on_change.clone();
    // The text and the switch are neighbors, because a click on the switch also
    // reaches the elements around it.
    let text = div()
        .id(label)
        .flex_1()
        .min_w_0()
        .pr_4()
        .map(|this| {
            if is_disabled {
                this.opacity(DISABLED_OPACITY)
            } else {
                this.on_click(move |_, _, cx| on_click(!is_on, cx))
            }
        })
        // VoiceOver reads the same text as the name of the switch.
        .child(label);
    let switch = Switch::new("switch")
        .small()
        .flex_none()
        .accessibility_label(label)
        .checked(is_on)
        .disabled(is_disabled)
        .on_change(move |is_on, _, cx| on_change(*is_on, cx));
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().flex().items_center().child(text).child(switch))
}

/// Explains how the user creates the first desk.
fn no_desks() -> Empty {
    Empty::new().header(
        EmptyHeader::new()
            .media(
                EmptyMedia::new()
                    .with_variant(EmptyMediaVariant::Icon)
                    .child(Icon::new(Page::Desks.icon())),
            )
            .title(
                EmptyTitle::new()
                    .text_size(TITLE)
                    .child(text!("No desks yet")),
            )
            .description(EmptyDescription::new().text_size(BODY).child(text!(
                "Arrange your displays in the panel, and select Save as desk. Narabe restores \
                 the desk when you connect the same displays again."
            ))),
    )
}

fn is_valid_name(name: &str, id: u32, settings: &Settings) -> bool {
    !name.is_empty() && !settings.has_desk_named(name, Some(id))
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<Settings>().clone();
        self.update_names(&settings.desks, window, cx);
        let version = match BUILD {
            Some(build) => format!("Narabe {VERSION} ({build})"),
            None => format!("Narabe {VERSION}"),
        };
        let website = button("website", "Narabe on GitHub")
            .outline()
            .on_click(|_, window, cx| {
                window.dispatch_action(Box::new(OpenWebsite), cx);
            });
        let pages = SettingsPages::new("settings")
            .state(&self.pages)
            .searchable(false)
            .sidebar_width(SIDEBAR_WIDTH)
            .page(Self::general_page(cx))
            .page(Self::shortcuts_page(&settings, cx))
            .page(Self::desks_page(&settings, cx));
        window_root(cx)
            .bg(cx.theme().background)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_close))
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().child(pages))
            .child(
                StatusBar::new()
                    .flex_none()
                    .left(note(version, cx))
                    .right(website),
            )
    }
}
