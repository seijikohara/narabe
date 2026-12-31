//! The field for the size of a display that reports none or a wrong one.

use gpui_kit::{
    Context, Div, Entity, Window,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::ButtonVariants as _,
        input::{Input, InputEvent, InputState},
    },
    div,
    prelude::*,
};
use narabe_core::{Diagonal, Display, DisplayKey, LengthUnit};

use crate::{
    settings::Settings,
    ui::components::{button, note},
};

use super::Panel;

/// The size that the user enters.
pub(super) struct SizeForm {
    /// The display with this size.
    key: DisplayKey,
    /// The region of the user can change while the field is open.
    unit: LengthUnit,
    input: Entity<InputState>,
}

impl Panel {
    /// Creates the button that shows the size and opens the field.
    pub(super) fn size_button(
        &self,
        display: &Display,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if self.size_form.is_some() {
            return None;
        }
        let unit = self.desktop.read(cx).length_unit();
        let label = display.diagonal().map_or_else(
            || "Enter size…".to_owned(),
            |diagonal| format!("Diagonal {} {}", unit.number(diagonal), unit.symbol()),
        );
        let (key, diagonal) = (display.key.clone(), display.diagonal());
        let button = button("diagonal", label)
            .outline()
            .tooltip("Changes the size with which Narabe calculates")
            .on_click(cx.listener(move |this, _, window, cx| {
                this.enter_size(key.clone(), diagonal, window, cx);
            }));
        Some(button)
    }

    /// Asks for the size of a display.
    fn enter_size(
        &mut self,
        key: DisplayKey,
        diagonal: Option<f64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let unit = self.desktop.read(cx).length_unit();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(field_label(unit))
                .default_value(diagonal.map_or_else(String::new, |value| unit.number(value)))
                // The menu would take the focus, which closes the panel.
                .context_menu(false)
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => this.save_size(window, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        })
        .detach();
        self.size_form = Some(SizeForm { key, unit, input });
        self.new_desk = None;
        cx.notify();
    }

    /// Closes the field if the panel no longer shows the size of its display.
    pub(super) fn drop_old_size_form(&mut self, cx: &mut Context<Self>) {
        let shown = self
            .selected(cx)
            .filter(|display| display.placement.mirrors.is_none())
            .map(|display| &display.key);
        if self.size_form.as_ref().map(|form| &form.key) != shown {
            self.size_form = None;
        }
    }

    fn save_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.size_form else {
            return;
        };
        if let Some(diagonal) = form.diagonal(cx) {
            self.set_size(Some(diagonal), window, cx);
        }
    }

    /// Replaces the size of the display, and closes the field.
    fn set_size(
        &mut self,
        diagonal: Option<Diagonal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(form) = self.size_form.take() {
            self.desktop.update(cx, |desktop, cx| {
                desktop.set_diagonal(&form.key, diagonal, cx);
            });
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn size_form(&self, display: &Display, cx: &mut Context<Self>) -> Option<Div> {
        let form = self
            .size_form
            .as_ref()
            .filter(|form| form.key == display.key)?;
        let can_save = form.diagonal(cx).is_some();
        let has_text = !form.input.read(cx).value().trim().is_empty();
        let problem = (has_text && !can_save).then(|| {
            let (minimum, maximum) = form.unit.limits();
            format!(
                "Enter a number from {minimum} to {maximum} {}.",
                form.unit.name()
            )
        });
        let settings = cx.global::<Settings>();
        let reset = settings.diagonals.contains_key(&display.key).then(|| {
            button("reset-size", "Reset")
                .outline()
                .tooltip("Uses the size that the display reports")
                .on_click(cx.listener(|this, _, window, cx| this.set_size(None, window, cx)))
        });
        let cancel = button("cancel-size", "Cancel")
            .outline()
            .on_click(cx.listener(|this, _, window, cx| {
                this.size_form = None;
                this.focus.focus(window, cx);
                cx.notify();
            }));
        let save = button("save-size", "Save")
            .primary()
            .disabled(!can_save)
            .on_click(cx.listener(|this, _, window, cx| this.save_size(window, cx)));
        let input = Input::new(&form.input)
            .small()
            .aria_label(field_label(form.unit));
        let controls = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().min_w_0().child(input))
            .child(cancel)
            .children(reset)
            .child(save);
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(controls)
                .children(problem.map(|problem| {
                    note(problem, cx)
                        .debug_selector(|| "size problem".to_owned())
                        .text_color(cx.theme().danger)
                })),
        )
    }
}

/// Returns the name of the field.
fn field_label(unit: LengthUnit) -> String {
    format!("Diagonal in {}", unit.name())
}

impl SizeForm {
    /// Returns `None` if the text is not a plausible size.
    fn diagonal(&self, cx: &Context<Panel>) -> Option<Diagonal> {
        self.unit.diagonal(&self.input.read(cx).value())
    }
}
