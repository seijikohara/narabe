//! Stateless building blocks that several windows use.

use gpui_kit::{
    AnyView, App, Div, ElementId, FontWeight, Hsla, MouseButton, Pixels, Role, SharedString,
    Stateful, Window,
    component::{
        ActiveTheme as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        tooltip::Tooltip,
    },
    div,
    prelude::*,
    px, relative,
};

use crate::{
    actions::{FocusNextControl, FocusPreviousControl, Minimize, WINDOW_CONTEXT},
    assets::IconName,
    theme::{BODY, CAPTION, TITLE},
};

/// The version of the app. `script/bundle` passes the version of a published
/// build to the compiler.
pub const VERSION: &str = match option_env!("NARABE_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// Identifies the build. `script/bundle` passes the value to the compiler.
pub const BUILD: Option<&str> = option_env!("NARABE_BUILD");

/// The height of buttons.
pub const CONTROL_HEIGHT: Pixels = px(26.);
/// The largest width of a tooltip. A longer text has several lines, because a
/// window does not show anything outside its edges.
const TOOLTIP_WIDTH: Pixels = px(280.);

/// The opacity of a control that the user cannot use now.
pub const DISABLED_OPACITY: f32 = 0.45;
/// The opacity of the shadow below messages.
const SHADOW_OPACITY: f32 = 0.3;

/// Prevents a button from passing the Space key to the key bindings of the
/// window.
const BUTTON_CONTEXT: &str = "Button";

/// Creates the root element of a window, with the commands and the text style
/// that every window has.
///
/// The commands work only if this element or an element inside it has the
/// keyboard focus. Each window adds its own background and its own handler of
/// [`CloseWindow`](crate::actions::CloseWindow).
pub fn window_root(cx: &App) -> Div {
    div()
        .key_context(WINDOW_CONTEXT)
        .on_action(|_: &Minimize, window, _| window.minimize_window())
        .on_action(|_: &FocusNextControl, window, cx| window.focus_next(cx))
        .on_action(|_: &FocusPreviousControl, window, cx| window.focus_prev(cx))
        .size_full()
        .text_color(cx.theme().foreground)
        .text_size(BODY)
        .line_height(relative(1.4))
}

/// Draws an icon in one color.
pub fn icon(name: IconName, color: Hsla) -> Icon {
    Icon::new(name).size_4().flex_none().text_color(color)
}

/// Creates the text of a control. The buttons of the library have larger text.
pub fn control_text(text: impl Into<SharedString>) -> Div {
    div().text_size(BODY).child(text.into())
}

/// Creates a button with a text.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    let label = label.into();
    Button::new(id)
        .small()
        .accessibility_label(label.clone())
        .child(control_text(label))
}

/// Creates a button that shows only an icon. VoiceOver reads the label.
pub fn icon_button(
    id: impl Into<ElementId>,
    name: IconName,
    label: impl Into<SharedString>,
) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .icon(Icon::new(name))
        .accessibility_label(label)
}

/// Adds an explanation to a button. The tooltip of a button has one line, so a
/// long explanation needs an element around the button.
pub fn explained(button: Button, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    div()
        .id(text.clone())
        .flex_none()
        .tooltip(tooltip(text))
        .child(button)
}

/// Creates the title of a section.
pub fn section_title(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(TITLE)
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

/// Creates a text that explains a control.
pub fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(CAPTION)
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Creates the base of a control that reacts to clicks, Return, and Space.
///
/// Every control has a name for screen readers and a visible focus ring.
pub fn control(
    id: impl Into<ElementId>,
    role: Role,
    label: impl Into<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let focus_ring = cx.theme().ring;
    let label = label.into();
    div()
        .id(id)
        // The tests find a control by its name.
        .debug_selector(|| label.to_string())
        .role(role)
        .aria_label(label)
        .key_context(BUTTON_CONTEXT)
        .tab_index(0)
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .focus_visible(move |style| style.border_color(focus_ring))
        // In the title bar, the event would also move the window.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// Returns the content for the `tooltip` method of an element. A long text has
/// several lines.
pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |window, cx| {
        Tooltip::new(text.clone())
            .max_w(TOOLTIP_WIDTH)
            .build(window, cx)
    }
}

/// Creates a surface that appears above other content.
pub fn floating(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .bg(theme.popover)
        .border_1()
        .border_color(theme.border)
        .rounded(px(7.))
        .shadow(vec![gpui_kit::BoxShadow {
            color: gpui_kit::black().opacity(SHADOW_OPACITY),
            offset: gpui_kit::point(px(0.), px(4.)),
            blur_radius: px(14.),
            spread_radius: px(0.),
            inset: false,
        }])
        .text_color(theme.foreground)
}
