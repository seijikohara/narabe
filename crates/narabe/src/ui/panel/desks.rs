//! The list of the saved arrangements in the panel.

use gpui_kit::{
    Context, Div, Pixels, Window,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        input::{Input, InputEvent, InputState},
    },
    div,
    prelude::*,
    px,
};
use narabe_core::Desk;

use crate::{
    assets::IconName,
    settings::Settings,
    ui::{
        components::{button, caption, control_text, explained, icon, note, section_title},
        confirmation::ANSWER_FIRST,
    },
};

use super::{PADDING, Panel};

/// The height of a longer list, which scrolls. Half of a row shows that the list
/// continues.
const MAXIMUM_HEIGHT: Pixels = px(5.5 * 28.);
/// The header keeps its height without the button.
const HEADER_HEIGHT: Pixels = px(26.);
const ROW_HEIGHT: Pixels = px(28.);
/// The icon in a row is below the title, so the hover color needs this space.
const ROW_INSET: Pixels = px(6.);

impl Panel {
    pub(super) fn desks(&self, cx: &mut Context<Self>) -> Div {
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
            .map(|desk| self.desk_row(desk, cx))
            .collect();
        let has_trial = self.desktop.read(cx).trial().is_some();
        let save = button("save-desk", "Save as desk…")
            .outline()
            .icon(IconName::Plus)
            .disabled(has_trial)
            .when(has_trial, |this| this.tooltip(ANSWER_FIRST))
            .on_click(cx.listener(|this, _, window, cx| this.name_desk(window, cx)));
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .h(HEADER_HEIGHT)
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
            .children(self.new_desk_form(cx))
            .when(is_empty && self.new_desk.is_none(), |this| {
                this.child(note(
                    "Save this arrangement. Narabe restores it when you connect the same \
                     displays again.",
                    cx,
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

    fn desk_row(&self, desk: Desk, cx: &mut Context<Self>) -> Div {
        let desktop = self.desktop.read(cx);
        let (is_current, has_trial) = (desktop.is_current(&desk), desktop.trial().is_some());
        let (id, name) = (desk.id, desk.name.clone());
        let shortcut = desk
            .shortcut
            .as_ref()
            .and_then(|text| text.parse::<narabe_macos::Shortcut>().ok())
            .map(narabe_macos::Shortcut::label);
        // VoiceOver reads only the name of the button.
        let spoken_name = shortcut
            .as_ref()
            .map_or_else(|| name.clone(), |shortcut| format!("{name}, {shortcut}"));
        let hint = if has_trial {
            ANSWER_FIRST.to_owned()
        } else {
            format!("Replaces {name} with this arrangement")
        };
        let apply = Button::new(("desk", id as usize))
            .ghost()
            .accessibility_label(spoken_name)
            .aria_selected(is_current)
            .flex_1()
            .min_w_0()
            .h(ROW_HEIGHT)
            .px(ROW_INSET)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.desktop
                    .update(cx, |desktop, cx| desktop.apply_desk(&desk, cx));
            }))
            .child(div().size_4().flex_none().when(is_current, |this| {
                this.child(icon(IconName::Check, cx.theme().foreground))
            }))
            .child(control_text(name).flex_1().min_w_0().truncate())
            .children(shortcut.map(|shortcut| caption(shortcut, cx).flex_none()));
        let update = button(("update", id as usize), "Update")
            .outline()
            .disabled(has_trial)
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
                this.child(explained(update, hint).pr(ROW_INSET))
            })
    }

    /// Asks for the name of a new desk.
    fn name_desk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Name, for example Office")
                // The menu would take the focus, which closes the panel.
                .context_menu(false)
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => this.save_desk(window, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        })
        .detach();
        self.new_desk = Some(input);
        self.size_form = None;
        cx.notify();
    }

    fn save_desk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.new_desk else {
            return;
        };
        let name = input.read(cx).value().trim().to_owned();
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

    fn new_desk_form(&self, cx: &mut Context<Self>) -> Option<Div> {
        let input = self.new_desk.as_ref()?;
        let name = input.read(cx).value();
        let name = name.trim();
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
                                .child(Input::new(input).small().aria_label("Name of the desk")),
                        )
                        .child(button("cancel", "Cancel").outline().on_click(cx.listener(
                            |this, _, window, cx| {
                                this.new_desk = None;
                                this.focus.focus(window, cx);
                                cx.notify();
                            },
                        )))
                        .child(
                            button("save", "Save")
                                .primary()
                                .disabled(!can_save)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_desk(window, cx);
                                })),
                        ),
                )
                .children(problem.map(|problem| note(problem, cx))),
        )
    }
}
