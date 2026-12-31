//! The list of the saved arrangements in the panel.

use gpui::{Context, Div, KeyDownEvent, Pixels, Role, Window, div, prelude::*, px};
use narabe_core::Desk;

use crate::{
    assets::Icon,
    settings::Settings,
    theme::Theme,
    ui::{
        components::{Button, CONTROL_HEIGHT, control, icon, note, section_title},
        confirmation::ANSWER_FIRST,
        text_input::TextInput,
    },
};

use super::{PADDING, Panel};

/// The height of a longer list, which scrolls. Half of a row shows that the list
/// continues.
const MAXIMUM_HEIGHT: Pixels = px(5.5 * 28.);
/// The icon in a row is below the title, so the hover color needs this space.
const ROW_INSET: Pixels = px(6.);

impl Panel {
    pub(super) fn desks(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let displays = self.desktop.read(cx).displays().to_vec();
        let desks: Vec<_> = cx
            .global::<Settings>()
            .desks
            .iter()
            .filter(|desk| desk.matches(&displays))
            .cloned()
            .collect();
        let is_empty = desks.is_empty();
        let rows: Vec<_> = desks
            .into_iter()
            .map(|desk| self.desk_row(desk, theme, cx))
            .collect();
        let has_trial = self.desktop.read(cx).trial().is_some();
        let save = Button::new("save-desk", "Save as desk…")
            .icon(Icon::Plus)
            .enabled(!has_trial)
            .when(has_trial, |this| this.hint(ANSWER_FIRST))
            .on_click(cx.listener(|this, _, window, cx| this.name_desk(window, cx)));
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .h(CONTROL_HEIGHT)
            .child(section_title("Desks"))
            .when(self.new_desk.is_none(), |this| this.child(save));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px(PADDING)
            .pt_3()
            .pb_4()
            .child(header)
            .children(self.new_desk_form(theme, cx))
            .when(is_empty && self.new_desk.is_none(), |this| {
                this.child(note(
                    "Save this arrangement. Narabe restores it when you connect the same \
                     displays again.",
                    theme,
                ))
            })
            .when(!is_empty, |this| {
                this.child(
                    div()
                        .id("desks")
                        .flex()
                        .flex_col()
                        .mx(-ROW_INSET)
                        .max_h(MAXIMUM_HEIGHT)
                        .overflow_y_scroll()
                        .children(rows),
                )
            })
    }

    fn desk_row(&self, desk: Desk, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let desktop = self.desktop.read(cx);
        let (is_current, has_trial) = (desktop.is_current(&desk), desktop.trial().is_some());
        let (id, name) = (desk.id, desk.name.clone());
        let hover = theme.hover;
        let shortcut = desk
            .shortcut
            .as_ref()
            .and_then(|text| text.parse::<narabe_macos::Shortcut>().ok())
            .map(narabe_macos::Shortcut::label);
        let apply = control(("desk", id as usize), Role::Button, name.clone(), theme)
            .aria_selected(is_current)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_2()
            .h(px(28.))
            .px(ROW_INSET)
            .rounded(px(6.))
            .hover(move |style| style.bg(hover))
            .active(|style| style.opacity(0.7))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.desktop
                    .update(cx, |desktop, cx| desktop.apply_desk(&desk, cx));
            }))
            .child(
                div()
                    .size(px(16.))
                    .flex_none()
                    .when(is_current, |this| this.child(icon(Icon::Check, theme.text))),
            )
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .children(shortcut.map(|shortcut| note(shortcut, theme).flex_none()));
        let update = Button::new(("update", id as usize), "Update")
            .hint(if has_trial {
                ANSWER_FIRST.to_owned()
            } else {
                format!("Replaces {name} with this arrangement")
            })
            .enabled(!has_trial)
            .on_click(cx.listener(move |this, _, _, cx| {
                let desktop = this.desktop.clone();
                desktop.update(cx, |desktop, cx| desktop.update_desk(id, cx));
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .child(apply)
            .when(!is_current, |this| {
                this.child(div().pr(ROW_INSET).child(update))
            })
    }

    /// Asks for the name of a new desk.
    fn name_desk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| TextInput::new("Name of the desk", "Name, for example Office", cx));
        gpui::Focusable::focus_handle(input.read(cx), cx).focus(window, cx);
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        self.new_desk = Some(input);
        self.size_form = None;
        cx.notify();
    }

    fn save_desk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.new_desk else {
            return;
        };
        let name = input.read(cx).text().trim().to_owned();
        let has_trial = self.desktop.read(cx).trial().is_some();
        if has_trial || name.is_empty() || cx.global::<Settings>().has_desk_named(&name, None) {
            return;
        }
        let desktop = self.desktop.clone();
        desktop.update(cx, |desktop, cx| desktop.save_desk(name, cx));
        self.new_desk = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn new_desk_form(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let input = self.new_desk.as_ref()?;
        let name = input.read(cx).text().trim();
        let is_known = cx.global::<Settings>().has_desk_named(name, None);
        let has_trial = self.desktop.read(cx).trial().is_some();
        let can_save = !name.is_empty() && !is_known && !has_trial;
        let problem = if has_trial {
            Some(ANSWER_FIRST)
        } else {
            is_known.then_some("Another desk has this name. Enter another one.")
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .on_key_down(cx.listener(
                                    |this, event: &KeyDownEvent, window, cx| {
                                        if event.keystroke.key == "enter" {
                                            this.save_desk(window, cx);
                                        }
                                    },
                                ))
                                .child(input.clone()),
                        )
                        .child(Button::new("cancel", "Cancel").on_click(cx.listener(
                            |this, _, window, cx| {
                                this.new_desk = None;
                                this.focus.focus(window, cx);
                                cx.notify();
                            },
                        )))
                        .child(
                            Button::new("save", "Save")
                                .primary()
                                .enabled(can_save)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_desk(window, cx);
                                })),
                        ),
                )
                .children(problem.map(|problem| note(problem, theme))),
        )
    }
}
