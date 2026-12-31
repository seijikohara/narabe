//! The lists that open below a button of the panel.

use gpui_kit::{
    Context, Div, Pixels, Role, SharedString, Toggled, anchored,
    component::{ActiveTheme as _, button::Button},
    deferred, div,
    prelude::*,
    px,
};

use crate::{
    assets::IconName,
    theme::CAPTION,
    theme::tabular_digits,
    ui::components::{CONTROL_HEIGHT, control, floating, icon, note},
};

use super::Panel;

/// A longer list scrolls.
const MAXIMUM_HEIGHT: Pixels = px(280.);
const MINIMUM_WIDTH: Pixels = px(150.);
/// The distance to the edges of the panel.
const MARGIN: Pixels = px(8.);

/// A list of the panel. At most one is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    /// All sizes of the desktop.
    Sizes,
    /// The refresh rates for the current size.
    RefreshRates,
    /// The displays whose image the selected display can show.
    Mirror,
}

type SelectHandler = Box<dyn Fn(&mut Panel, &mut Context<Panel>)>;

/// An entry of a list.
pub struct MenuItem {
    label: SharedString,
    note: Option<&'static str>,
    is_selected: bool,
    on_select: SelectHandler,
}

impl MenuItem {
    pub fn new(
        label: impl Into<SharedString>,
        is_selected: bool,
        on_select: impl Fn(&mut Panel, &mut Context<Panel>) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            note: None,
            is_selected,
            on_select: Box::new(on_select),
        }
    }

    /// Adds a remark on the right side.
    pub fn note(mut self, note: Option<&'static str>) -> Self {
        self.note = note;
        self
    }
}

impl Panel {
    /// Creates a button that opens a list.
    pub(super) fn menu_button(
        &self,
        menu: Menu,
        button: Button,
        title: Option<&'static str>,
        items: Vec<MenuItem>,
        cx: &mut Context<Self>,
    ) -> Div {
        let button =
            button
                .outline()
                .dropdown_caret(true)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = Some(menu);
                    cx.notify();
                }));
        div()
            .relative()
            .child(button)
            .when(self.menu == Some(menu), |this| {
                let list = Self::menu_list(title, items, cx);
                this.child(
                    div()
                        .absolute()
                        .top(CONTROL_HEIGHT + px(4.))
                        .left_0()
                        .child(
                            deferred(anchored().snap_to_window_with_margin(MARGIN).child(list))
                                // The list is in front of the backdrop.
                                .with_priority(1),
                        ),
                )
            })
    }

    fn menu_list(
        title: Option<&'static str>,
        items: Vec<MenuItem>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let hover = theme.accent;
        let rows = items.into_iter().enumerate().map(|(index, item)| {
            let on_select = item.on_select;
            control(
                ("menu-item", index),
                Role::MenuItemRadio,
                item.label.clone(),
                cx,
            )
            .aria_toggled(Toggled::from(item.is_selected))
            .flex()
            .flex_none()
            .items_center()
            .gap_1p5()
            .h(CONTROL_HEIGHT)
            .pl_1p5()
            .pr_2p5()
            .rounded(px(6.))
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.menu = None;
                this.focus.focus(window, cx);
                on_select(this, cx);
                cx.notify();
            }))
            .child(
                div()
                    .size(px(16.))
                    .flex_none()
                    .when(item.is_selected, |this| {
                        this.child(icon(IconName::Check, theme.foreground))
                    }),
            )
            .child(div().flex_1().whitespace_nowrap().child(item.label))
            .children(item.note.map(|text| {
                div()
                    .pl_3()
                    .text_size(CAPTION)
                    .text_color(theme.muted_foreground)
                    .whitespace_nowrap()
                    .child(text)
            }))
        });
        floating(cx)
            .id("menu")
            .role(Role::Menu)
            .occlude()
            .flex()
            .flex_col()
            .min_w(MINIMUM_WIDTH)
            .max_h(MAXIMUM_HEIGHT)
            .p_1()
            .overflow_y_scroll()
            .font_features(tabular_digits())
            .children(title.map(|title| note(title, cx).px_2().py_1()))
            .children(rows)
    }

    /// Creates an invisible area behind the list. A click on it closes the list
    /// and has no other effect.
    pub(super) fn menu_backdrop(cx: &mut Context<Self>) -> impl IntoElement {
        let close = cx.listener(|this: &mut Self, _, window, cx| {
            this.menu = None;
            this.focus.focus(window, cx);
            cx.stop_propagation();
            cx.notify();
        });
        deferred(
            div()
                .id("menu-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .on_any_mouse_down(close),
        )
    }
}
