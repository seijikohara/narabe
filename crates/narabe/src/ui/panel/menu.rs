//! The buttons of the panel that open a list.

use std::rc::Rc;

use gpui_kit::{
    App, Context, Pixels, SharedString, WeakEntity, Window, anchored,
    component::{
        ActiveTheme as _,
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    deferred, div, point,
    prelude::*,
    px,
};

use crate::{
    theme::{CAPTION, tabular_digits},
    ui::components::button,
};

use super::Panel;

/// A longer list scrolls.
const MAXIMUM_HEIGHT: Pixels = px(280.);

type SelectHandler = Rc<dyn Fn(&mut Panel, &mut Context<Panel>)>;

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
            on_select: Rc::new(on_select),
        }
    }

    /// Adds a remark on the right side.
    pub fn note(mut self, note: Option<&'static str>) -> Self {
        self.note = note;
        self
    }
}

/// A button that opens a list.
#[derive(IntoElement)]
pub struct MenuButton {
    id: &'static str,
    label: SharedString,
    tooltip: &'static str,
    title: Option<&'static str>,
    items: Vec<MenuItem>,
    panel: WeakEntity<Panel>,
}

impl MenuButton {
    pub fn new(
        id: &'static str,
        label: impl Into<SharedString>,
        tooltip: &'static str,
        items: Vec<MenuItem>,
        cx: &Context<Panel>,
    ) -> Self {
        Self {
            id,
            label: label.into(),
            tooltip,
            title: None,
            items,
            panel: cx.weak_entity(),
        }
    }

    /// Adds a title above the entries.
    pub fn title(mut self, title: &'static str) -> Self {
        self.title = Some(title);
        self
    }
}

impl RenderOnce for MenuButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let is_open = window.use_keyed_state(self.id, cx, |_, _| false);
        let (title, items, panel) = (self.title, self.items, self.panel);
        let has_backdrop = *is_open.read(cx);
        let backdrop_size = window.viewport_size();
        let button =
            button(self.id, self.label)
                .tooltip(self.tooltip)
                .outline()
                .dropdown_caret(true)
                .dropdown_menu(move |menu, _, _| {
                    let menu = menu.max_h(MAXIMUM_HEIGHT).scrollable(true);
                    let menu = title.into_iter().fold(menu, |menu, title| {
                        menu.accessibility_label(title).label(title)
                    });
                    items.iter().fold(menu, |menu, item| {
                        let (on_select, panel) = (item.on_select.clone(), panel.clone());
                        menu.item(entry(item).checked(item.is_selected).on_click(
                            move |_, _, cx| {
                                // The panel exists while the user clicks on it.
                                let _ = panel.update(cx, |panel, cx| on_select(panel, cx));
                            },
                        ))
                    })
                })
                .on_open_change(move |&is_now_open, _, cx| {
                    is_open.update(cx, |is_open, cx| {
                        *is_open = is_now_open;
                        cx.notify();
                    });
                });
        div()
            .font_features(tabular_digits())
            .child(button)
            // The library passes the click that closes the list to the element
            // below the pointer. The backdrop stops the click.
            .when(has_backdrop, |this| {
                this.child(deferred(
                    anchored().position(point(px(0.), px(0.))).child(
                        div()
                            .occlude()
                            .w(backdrop_size.width)
                            .h(backdrop_size.height),
                    ),
                ))
            })
    }
}

fn entry(item: &MenuItem) -> PopupMenuItem {
    let label = item.label.clone();
    let Some(note) = item.note else {
        return PopupMenuItem::new(label);
    };
    PopupMenuItem::element({
        let label = label.clone();
        move |_, cx| {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_between()
                .gap_3()
                .whitespace_nowrap()
                .child(label.clone())
                .child(
                    div()
                        .text_size(CAPTION)
                        .text_color(cx.theme().muted_foreground)
                        .child(note),
                )
        }
    })
    .accessibility_label(label)
}
