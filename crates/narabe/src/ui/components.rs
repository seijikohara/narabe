//! Stateless building blocks that several windows use.

use std::panic::Location;

use gpui_kit::{
    AnyView, App, Div, ElementId, FontWeight, Hsla, Interactivity, KeyDownEvent, Pixels,
    SharedString, Stateful, Text, Window,
    component::{
        ActiveTheme as _, Icon, Sizable as _, WindowExt as _,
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

/// The largest width of a tooltip. A longer text has several lines, because a
/// window does not show anything outside its edges.
const TOOLTIP_WIDTH: Pixels = px(280.);

/// The opacity of the shadow below messages.
const SHADOW_OPACITY: f32 = 0.3;

/// Creates the root element of a window, with the commands and the text style
/// that every window has.
///
/// The commands work only if this element or an element inside it has the
/// keyboard focus. Each window adds its own background and its own handler of
/// [`CloseWindow`](crate::actions::CloseWindow).
pub fn window_root(cx: &App) -> Div {
    div()
        .key_context(WINDOW_CONTEXT)
        .capture_key_down(ignore_held_click)
        .on_action(|_: &Minimize, window, _| window.minimize_window())
        .on_action(|_: &FocusNextControl, window, cx| window.focus_next(cx))
        .on_action(|_: &FocusPreviousControl, window, cx| window.focus_prev(cx))
        .size_full()
        .text_color(cx.theme().foreground)
        .text_size(BODY)
        .line_height(relative(1.4))
}

/// Ignores the repetitions of a key that clicks a control.
///
/// A key can close a list or a window before the user releases the key. The
/// repetitions must not click the control that then receives the focus, because
/// the control can keep a new arrangement.
fn ignore_held_click(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    if !event.is_held {
        return;
    }
    let is_click = match event.keystroke.key.as_str() {
        "enter" => true,
        // The key repeats the character in a text field.
        "space" => !window.has_focused_input(cx),
        _ => false,
    };
    if is_click {
        window.prevent_default();
    }
}

/// Draws an icon in one color.
pub fn icon(name: IconName, color: Hsla) -> Icon {
    Icon::new(name).size_4().flex_none().text_color(color)
}

/// Gives a button a description for VoiceOver.
pub trait Described {
    /// Sets the text that VoiceOver reads after the name.
    fn accessibility_description(self, description: impl Into<SharedString>) -> Self;
}

impl Described for Button {
    fn accessibility_description(mut self, description: impl Into<SharedString>) -> Self {
        // The button of the library has no such method. Its tooltip also sets the
        // description, but that tooltip has one line.
        struct Node<'a>(&'a mut Button);

        impl InteractiveElement for Node<'_> {
            fn interactivity(&mut self) -> &mut Interactivity {
                self.0.interactivity()
            }
        }

        impl StatefulInteractiveElement for Node<'_> {}

        Node(&mut self).aria_description(description);
        self
    }
}

/// Creates a text that VoiceOver reads.
///
/// The place of the call identifies the text. Two texts from the same place need
/// parents with different IDs.
#[track_caller]
pub fn readable(text: impl Into<SharedString>) -> Text {
    Text::new(ElementId::CodeLocation(*Location::caller()), text.into())
}

/// Creates the text of a control. The buttons of the library have larger text.
///
/// VoiceOver reads only the name of the control, so the name must contain the
/// text.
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
/// long explanation needs an element around the button. VoiceOver reads the
/// explanation after the name of the button.
pub fn explained(button: Button, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    div()
        .id(text.clone())
        .flex_none()
        .tooltip(tooltip(text.clone()))
        .child(button.accessibility_description(text))
}

/// Creates the title of a section.
#[track_caller]
pub fn section_title(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(TITLE)
        .font_weight(FontWeight::SEMIBOLD)
        .child(readable(text))
}

/// Creates a text that explains a control.
#[track_caller]
pub fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    caption(readable(text), cx)
}

/// Creates a small text for an element that has the text in its name.
pub fn caption(text: impl IntoElement, cx: &App) -> Div {
    div()
        .text_size(CAPTION)
        .text_color(cx.theme().muted_foreground)
        .child(text)
}

/// Returns the content for the `tooltip` method of an element. A long text has
/// several lines.
pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |window, cx| {
        let text = text.clone();
        Tooltip::element(move |_, _| readable(text.clone()))
            .max_w(TOOLTIP_WIDTH)
            .build(window, cx)
    }
}

/// Creates the surface of a message or a sign.
///
/// The notifications of the library appear only inside a window of the app. A
/// message and a sign appear on a display without another window.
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
