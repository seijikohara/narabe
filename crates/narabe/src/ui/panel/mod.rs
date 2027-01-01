//! The panel below the icon in the menu bar.

mod arrangement;
mod desks;
mod drawing;
mod menu;
mod size_form;
mod text_size;

use std::collections::BTreeMap;

use gpui_kit::{
    App, Context, Div, Entity, FocusHandle, KeyDownEvent, Pixels, Render, SharedString, Size,
    Stateful, Subscription, Window,
    component::{
        ActiveTheme as _, Disableable as _,
        button::ButtonVariants as _,
        input::InputState,
        separator::Separator,
        slider::{Slider, SliderEvent, SliderState},
    },
    div,
    prelude::*,
    px, size, text,
};
use narabe_core::{Display, DisplayKey};
use narabe_macos::{BrightnessMethod, ItemPosition};

use crate::{
    actions::{CloseWindow, Quit, ShowSettings},
    assets::IconName,
    brightness::LastChange,
    desktop::{BRIGHTNESS_STEP, Desktop},
    menu_bar,
    popover::{self, fit_to_content},
    settings::Settings,
    theme::{follow_appearance, glass},
    ui::{
        components::{button, explained, icon, icon_button, note, section_title, window_root},
        identify,
    },
};
use arrangement::{Draft, Drag};
use menu::{MenuButton, MenuItem};
use size_form::SizeForm;

/// The size before the first measurement of the content.
pub const SIZE: Size<Pixels> = size(px(380.), px(620.));
/// The distance between the content and the edges of the panel.
const PADDING: Pixels = px(16.);
/// The space that a display needs above and below the panel. The value contains
/// the menu bar of a display with a notch.
const RESERVED_HEIGHT: Pixels = px(52.);
/// The width of a number in percent, so that the slider keeps its size.
const PERCENT_WIDTH: Pixels = px(38.);
/// The largest value of the slider. VoiceOver reads the value in percent.
const FULL_BRIGHTNESS: f32 = 100.;

/// The view of the panel.
pub struct Panel {
    focus: FocusHandle,
    desktop: Entity<Desktop>,
    /// The display with the panel. Its points are the unit of the samples.
    display_id: Option<u64>,
    /// The display that the user selected. The main display is selected until
    /// then.
    selected: Option<DisplayKey>,
    /// The keyboard focus of each display in the drawing.
    tiles: BTreeMap<DisplayKey, FocusHandle>,
    drag: Option<Drag>,
    /// The arrangement that the user prepares with the keyboard.
    draft: Option<Draft>,
    /// The size of the desktop below the pointer.
    preview: Option<narabe_core::DesktopSize>,
    /// The brightness of the selected display.
    slider: Entity<SliderState>,
    /// The name of a desk that the user saves now.
    new_desk: Option<Entity<InputState>>,
    /// The size of a display that the user enters now.
    size_form: Option<SizeForm>,
    _subscriptions: [Subscription; 6],
}

/// Opens or closes the panel.
pub fn toggle(position: ItemPosition, cx: &mut App) {
    popover::toggle(position, SIZE, cx, Panel::new);
}

/// Opens the panel.
pub fn open(position: ItemPosition, cx: &mut App) {
    popover::open(position, SIZE, cx, Panel::new);
}

/// Closes the panel, for example before a window opens.
pub fn close(cx: &mut App) {
    popover::close(cx);
}

impl Panel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let desktop = Desktop::shared(cx);
        desktop.read(cx).read_brightness();
        let slider = cx.new(|_| SliderState::new().max(FULL_BRIGHTNESS).step(0.));
        menu_bar::set_highlighted(true, cx);
        Self {
            focus,
            display_id: window.display(cx).map(|display| display.id().into()),
            selected: None,
            tiles: BTreeMap::new(),
            drag: None,
            draft: None,
            preview: None,
            new_desk: None,
            size_form: None,
            _subscriptions: [
                cx.subscribe(&slider, |this, _, event, cx| {
                    if let SliderEvent::Change(value) = event {
                        this.change_brightness(value.end() / FULL_BRIGHTNESS, cx);
                    }
                }),
                follow_appearance(window, cx),
                cx.observe(&desktop, |this, _, cx| {
                    this.drop_old_draft(cx);
                    this.drop_old_size_form(cx);
                    cx.notify();
                }),
                cx.observe_global::<Settings>(|_, cx| cx.notify()),
                // An open list or a button disappears together with its display.
                cx.on_focus_lost(window, |this, window, cx| this.focus.focus(window, cx)),
                cx.on_release(|_, cx| menu_bar::set_highlighted(false, cx)),
            ],
            slider,
            desktop,
        }
    }

    /// Returns the display whose settings the panel shows.
    fn selected<'a>(&self, cx: &'a App) -> Option<&'a Display> {
        let desktop = self.desktop.read(cx);
        self.selected
            .as_ref()
            .and_then(|key| desktop.display(key))
            .or_else(|| desktop.main_display())
            .or_else(|| desktop.displays().first())
    }

    fn select(&mut self, key: DisplayKey, cx: &mut Context<Self>) {
        self.selected = Some(key);
        self.preview = None;
        self.drop_old_size_form(cx);
        cx.notify();
    }

    /// Ends the innermost activity, or closes the panel.
    fn on_close(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        let has_other_activity =
            self.drag.is_some() || self.new_desk.is_some() || self.size_form.is_some();
        if !has_other_activity && self.draft.take().is_some() {
            // The focus stays on the display, so the user can move it again.
            cx.notify();
            return;
        }
        let is_active = self.drag.take().is_some()
            || self.new_desk.take().is_some()
            || self.size_form.take().is_some()
            || self.preview.take().is_some();
        if is_active {
            self.focus.focus(window, cx);
            cx.notify();
        } else {
            close(cx);
        }
    }

    fn display_settings(
        &self,
        display: &Display,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let desktop = self.desktop.read(cx);
        let key = display.key.clone();
        let label = desktop.label(&key).unwrap_or(&display.name).to_owned();
        let has_other_displays = desktop.displays().len() > 1;
        let source = display.placement.mirrors.as_ref();
        let source = source.map(|source| desktop.label(source).unwrap_or("another display"));
        let source = source.map(|source| format!("Shows the image of {source}"));
        let symbol = if display.is_builtin {
            IconName::Laptop
        } else {
            IconName::Monitor
        };
        let role = match (display.is_main(), &source) {
            _ if !has_other_displays => None,
            (true, _) => Some(note("Main display", cx).flex_none().into_any_element()),
            (false, Some(_)) => None,
            (false, None) => {
                let key = key.clone();
                let button = button("make-main", "Make main")
                    .outline()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.desktop
                            .update(cx, |desktop, cx| desktop.set_main(&key, cx));
                    }));
                Some(button.into_any_element())
            }
        };
        let is_mirror = source.is_some();
        div()
            // An open list belongs to one display, so it closes with the selection.
            .id(SharedString::from(display.key.0.clone()))
            .flex()
            .flex_col()
            .gap_4()
            .px(PADDING)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(26.))
                    .child(icon(symbol, cx.theme().muted_foreground))
                    .child(section_title(label).flex_1())
                    .children(role),
            )
            .children(source.map(|source| note(source, cx)))
            .when(!is_mirror, |this| this.child(self.text_size(display, cx)))
            .child(self.brightness(display, window, cx))
            .when(has_other_displays, |this| {
                this.child(self.actions(display, cx))
            })
    }

    fn change_brightness(&self, level: f32, cx: &mut Context<Self>) {
        if let Some(key) = self.selected(cx).map(|display| display.key.clone()) {
            self.desktop
                .update(cx, |desktop, cx| desktop.set_brightness(&key, level, cx));
        }
    }

    /// Changes the brightness by the same step as the keys of the keyboard.
    ///
    /// The step of the library also limits the positions of the pointer.
    fn on_slider_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let step = match event.keystroke.key.as_str() {
            "left" | "down" => -BRIGHTNESS_STEP,
            "right" | "up" => BRIGHTNESS_STEP,
            _ => return,
        };
        cx.stop_propagation();
        self.slider.update(cx, |slider, cx| {
            slider.step_thumb(false, step * FULL_BRIGHTNESS, window, cx);
        });
    }

    fn brightness(&self, display: &Display, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let reading = self.desktop.read(cx).brightness(&display.key);
        let level = reading.and_then(|reading| reading.level);
        let explanation = match reading {
            None => Some("Reading the brightness…"),
            Some(reading) => match (reading.level, reading.last_change, reading.method) {
                (None, ..) => {
                    Some("The display does not report its brightness. Use the buttons on it.")
                }
                (Some(_), LastChange::Rejected, _) => {
                    Some("The display rejected the change. Use the buttons on it.")
                }
                (Some(_), LastChange::Ignored, _) => {
                    Some("The display ignored the change. Use the buttons on it.")
                }
                (Some(_), LastChange::Accepted, BrightnessMethod::Image) => {
                    Some("Dimmed by software")
                }
                (Some(_), LastChange::Accepted, _) => None,
            },
        };
        // The keyboard, a shortcut, or another app can also change the brightness.
        let value = level.unwrap_or_default() * FULL_BRIGHTNESS;
        if self.slider.read(cx).value().end() != value {
            self.slider
                .update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
        let slider = div()
            .flex_1()
            // Half of the thumb is outside the slider at each end.
            .px_1()
            .when(level.is_some(), |this| {
                this.capture_key_down(cx.listener(Self::on_slider_key))
            })
            .child(
                Slider::new(&self.slider)
                    .disabled(level.is_none())
                    .accessibility_label("Brightness"),
            );
        let percent = level.map(|level| format!("{:.0}%", level * 100.));
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon(IconName::Sun, cx.theme().muted_foreground))
                    .child(slider)
                    .child(
                        div()
                            .w(PERCENT_WIDTH)
                            .flex_none()
                            .text_right()
                            .font_features(crate::theme::tabular_digits())
                            .children(percent.map(|percent| text!(percent))),
                    ),
            )
            .children(explanation.map(|text| {
                note(text, cx)
                    .debug_selector(|| "brightness note".to_owned())
                    .pl_6()
            }))
    }

    /// Creates the commands that need more than one display.
    fn actions(&self, display: &Display, cx: &mut Context<Self>) -> Div {
        let desktop = self.desktop.read(cx);
        let key = display.key.clone();
        let label = desktop.label(&key).unwrap_or(&display.name);
        let is_mirror = display.placement.mirrors.is_some();
        let has_matching_texts = desktop.has_matching_texts(&key);
        let hint = matching_hint(desktop, display, label);
        let has_twins = desktop.twins().is_some();
        let reference = key.clone();
        let matching = button("match", "Match text sizes")
            .icon(IconName::ALargeSmall)
            .primary()
            .disabled(has_matching_texts)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.desktop
                    .update(cx, |desktop, cx| desktop.match_text_sizes(&reference, cx));
            }));
        let swap = button("swap", "Swap")
            .outline()
            .icon(IconName::ArrowLeftRight)
            .tooltip("Exchanges the two displays of the same model")
            .on_click(cx.listener(|this, _, _, cx| {
                this.desktop.update(cx, Desktop::swap_twins);
            }));
        let mirror = if is_mirror {
            button("mirror", "Stop mirroring")
                .outline()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.desktop
                        .update(cx, |desktop, cx| desktop.set_mirror(&key, None, cx));
                }))
                .into_any_element()
        } else {
            self.mirror_menu(&key, cx).into_any_element()
        };
        div()
            .flex()
            .gap_2()
            .when(!is_mirror, |this| this.child(explained(matching, hint)))
            .when(has_twins, |this| this.child(swap))
            .child(mirror)
    }

    fn mirror_menu(&self, key: &DisplayKey, cx: &mut Context<Self>) -> MenuButton {
        let desktop = self.desktop.read(cx);
        let items = desktop
            .labeled_displays()
            .filter(|(display, _)| &display.key != key && display.placement.mirrors.is_none())
            .map(|(display, label)| {
                let (key, source) = (key.clone(), display.key.clone());
                MenuItem::new(label.to_owned(), false, move |this, cx| {
                    this.desktop.update(cx, |desktop, cx| {
                        desktop.set_mirror(&key, Some(&source), cx);
                    });
                })
            })
            .collect();
        let tooltip = "Shows the image of another display";
        MenuButton::new("mirror", "Mirror", tooltip, items, cx).title("Show the image of")
    }

    fn footer(cx: &App) -> Div {
        div()
            .flex()
            .items_center()
            .gap_1()
            .px(PADDING)
            .py_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                button("identify", "Identify")
                    .outline()
                    .icon(IconName::Hash)
                    .tooltip("Shows the name and the number on each display")
                    .on_click(|_, _, cx| identify::show(cx)),
            )
            .child(div().flex_1())
            .child(
                icon_button("settings", IconName::SlidersHorizontal, "Settings")
                    .tooltip_with_action("Settings", &ShowSettings, None)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(ShowSettings), cx)),
            )
            .child(
                icon_button("quit", IconName::Power, "Quit Narabe")
                    .tooltip_with_action("Quit Narabe", &Quit, None)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(Quit), cx)),
            )
    }
}

/// Describes the button that matches the text sizes, or explains why it is
/// disabled.
pub(super) fn matching_hint(desktop: &Desktop, display: &Display, label: &str) -> String {
    if !desktop.has_matching_texts(&display.key) {
        return format!("Makes texts on the other displays as large as on {label}");
    }
    if display.physical_size.is_none() {
        return format!("{label} does not report its physical size. Click Enter size");
    }
    let mut others = desktop
        .displays()
        .iter()
        .filter(|other| other.key != display.key);
    if others.all(|other| other.physical_size.is_none()) {
        return "The other displays do not report their physical size. Select one, and click \
                Enter size"
            .to_owned();
    }
    "The other displays already have the closest size".to_owned()
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = div().flex_none().w_full().flex().flex_col();
        let content = match self.selected(cx).cloned() {
            None => content.child(
                div()
                    .p(PADDING)
                    .child(text!("No display is connected. Connect one to arrange it.")),
            ),
            Some(display) => content
                .child(self.arrangement(&display.key, window, cx))
                .child(self.display_settings(&display, window, cx).pt_3().pb_4())
                .child(Separator::horizontal())
                .child(self.desks(cx)),
        };
        let content = content.child(Self::footer(cx));
        window_root(cx)
            .on_children_prepainted(|children, window, cx| {
                if let Some(content) = children.first() {
                    let available = window
                        .display(cx)
                        .map(|display| display.bounds().size.height - RESERVED_HEIGHT);
                    let height = content.size.height;
                    fit_to_content(
                        available.map_or(height, |limit| height.min(limit)),
                        window,
                        cx,
                    );
                }
            })
            .id("panel")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_close))
            .bg(glass(cx))
            .overflow_y_scroll()
            .child(content)
    }
}
