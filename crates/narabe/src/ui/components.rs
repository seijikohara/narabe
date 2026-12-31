//! Stateless building blocks that several windows use.

use gpui_kit::{
    AnyView, App, ClickEvent, Div, ElementId, FocusHandle, FontWeight, Hsla, MouseButton, Pixels,
    Role, SharedString, Stateful, Toggled, Window,
    component::{ActiveTheme as _, Theme},
    div,
    prelude::*,
    px, relative, svg,
};

use crate::{
    actions::{FocusNextControl, FocusPreviousControl, Minimize, WINDOW_CONTEXT},
    assets::Icon,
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
/// The size of the text in controls.
pub const TEXT_SIZE: Pixels = px(12.5);

/// The size of the text that explains a control.
pub const NOTE_SIZE: Pixels = px(11.5);
/// A longer text in a tooltip needs more than one line.
const TOOLTIP_WIDTH: Pixels = px(280.);
/// The size of the title of a section.
pub const SECTION_SIZE: Pixels = px(13.);

/// The opacity of a control that the user cannot use now.
pub const DISABLED_OPACITY: f32 = 0.45;

/// The opacity of the shadow below tooltips and messages.
const SHADOW_OPACITY: f32 = 0.3;

/// Prevents a button from passing the Space key to the key bindings of the
/// window.
const BUTTON_CONTEXT: &str = "Button";

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Creates the root element of a window, with the commands and the text style
/// that every window has.
///
/// The commands work only if this element or an element inside it has the
/// keyboard focus. Each window adds its own background and its own handler of
/// [`CloseWindow`](crate::actions::CloseWindow).
pub fn window_root(theme: &Theme) -> Div {
    div()
        .key_context(WINDOW_CONTEXT)
        .on_action(|_: &Minimize, window, _| window.minimize_window())
        .on_action(|_: &FocusNextControl, window, cx| window.focus_next(cx))
        .on_action(|_: &FocusPreviousControl, window, cx| window.focus_prev(cx))
        .size_full()
        .text_color(theme.foreground)
        .text_size(TEXT_SIZE)
        .line_height(relative(1.4))
}

/// Draws an icon in one color.
pub fn icon(icon: Icon, color: Hsla) -> impl IntoElement {
    svg()
        .path(icon.path())
        .size(px(16.))
        .flex_none()
        .text_color(color)
}

/// Creates the title of a section.
pub fn section_title(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(SECTION_SIZE)
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

/// Creates a text that explains a control.
pub fn note(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .text_size(NOTE_SIZE)
        .text_color(theme.muted_foreground)
        .child(text.into())
}

/// Creates the base of a control that reacts to clicks, Return, and Space.
///
/// Every control has a name for screen readers and a visible focus ring.
pub fn control(
    id: impl Into<ElementId>,
    role: Role,
    label: impl Into<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    let focus_ring = theme.ring;
    let label = label.into();
    div()
        .id(id)
        .role(role)
        .aria_label(label.clone())
        .debug_selector(|| label.to_string())
        .key_context(BUTTON_CONTEXT)
        .tab_index(0)
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .focus_visible(move |style| style.border_color(focus_ring))
        // In the title bar, the event would also move the window.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// A button with an icon, a text, or both.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    hint: Option<SharedString>,
    icon: Option<Icon>,
    shows_label: bool,
    opens_menu: bool,
    is_open: bool,
    focus: Option<FocusHandle>,
    is_primary: bool,
    is_enabled: bool,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hint: None,
            icon: None,
            shows_label: true,
            opens_menu: false,
            is_open: false,
            focus: None,
            is_primary: false,
            is_enabled: true,
            on_click: None,
        }
    }

    /// Creates a button that shows only an icon. A tooltip shows the label.
    pub fn icon_only(id: impl Into<ElementId>, label: impl Into<SharedString>, icon: Icon) -> Self {
        Self {
            shows_label: false,
            ..Self::new(id, label).icon(icon)
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Adds a shortcut or an explanation to the tooltip.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Marks a button that opens a menu.
    /// The explanation is hidden while the list is open, because it covers the list.
    pub fn opens_menu(mut self, is_open: bool) -> Self {
        self.opens_menu = true;
        self.is_open = is_open;
        self
    }

    /// Lets the window give the keyboard focus to the button.
    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// Marks the most important button of a window.
    pub fn primary(mut self) -> Self {
        self.is_primary = true;
        self
    }

    pub fn enabled(mut self, is_enabled: bool) -> Self {
        self.is_enabled = is_enabled;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        // A disabled button is not the next step of the user.
        let is_inverted = self.is_primary && self.is_enabled;
        let color = if is_inverted {
            theme.primary_foreground
        } else {
            theme.foreground
        };
        let (accent, background, hover) = (theme.primary, theme.secondary, theme.accent);
        let muted = theme.muted_foreground;
        let hint = match (self.shows_label, self.hint) {
            (true, hint) => hint,
            (false, None) => Some(self.label.clone()),
            (false, Some(hint)) => Some(format!("{}  {hint}", self.label).into()),
        };
        control(self.id, Role::Button, self.label.clone(), theme)
            .when_some(self.focus, |this, focus| this.track_focus(&focus))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_1p5()
            .h(CONTROL_HEIGHT)
            .min_w(CONTROL_HEIGHT)
            .when(self.shows_label, |this| this.px_2p5())
            .rounded(px(6.))
            .text_color(color)
            .when(is_inverted, |this| this.bg(accent))
            .when(!is_inverted && self.shows_label, |this| this.bg(background))
            .when(!is_inverted && self.is_enabled, |this| {
                this.hover(move |style| style.bg(hover))
            })
            .when(!self.is_enabled, |this| this.opacity(DISABLED_OPACITY))
            .when(self.is_enabled, |this| {
                this.active(|style| style.opacity(0.7))
                    .when_some(self.on_click, |this, handler| this.on_click(handler))
            })
            .when_some(self.icon, |this, name| this.child(icon(name, color)))
            .when(self.shows_label, |this| this.child(self.label))
            .when(self.opens_menu, |this| {
                this.pr_1().gap_0p5().child(icon(Icon::ChevronDown, muted))
            })
            .when_some(hint.filter(|_| !self.is_open), |this, hint| {
                this.tooltip(tooltip(hint))
            })
    }
}

/// Creates the tabs of a window. Exactly one tab is selected.
pub fn tabs<T: Copy + PartialEq + 'static>(
    options: &[T],
    selected: T,
    option_label: fn(T) -> &'static str,
    theme: &Theme,
    on_select: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Stateful<Div> {
    let (selection, hover) = (theme.background, theme.accent);
    div()
        .id("tabs")
        .role(Role::TabList)
        .flex()
        .flex_none()
        .p(px(2.))
        .rounded(px(8.))
        .bg(theme.secondary)
        .children(options.iter().map(|&option| {
            let is_selected = option == selected;
            let label = option_label(option);
            let on_select = on_select.clone();
            control(label, Role::Tab, label, theme)
                .aria_selected(is_selected)
                .flex()
                .items_center()
                .h(CONTROL_HEIGHT)
                .px_3()
                .rounded(px(6.))
                .text_color(if is_selected {
                    theme.foreground
                } else {
                    theme.muted_foreground
                })
                .map(|this| {
                    if is_selected {
                        this.bg(selection).shadow_xs()
                    } else {
                        this.hover(move |style| style.bg(hover))
                    }
                })
                .on_click(move |_, window, cx| on_select(option, window, cx))
                .child(label)
        }))
}

/// Creates a switch with a text on its left side. A click on the text also
/// changes the switch.
pub fn switch(
    label: &'static str,
    is_on: bool,
    theme: &Theme,
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    const TRACK: gpui_kit::Size<Pixels> = gpui_kit::size(px(30.), px(18.));
    const KNOB: Pixels = px(14.);
    let track = if is_on { theme.primary } else { theme.switch };
    let knob = theme.slider_thumb;
    control(label, Role::Switch, label, theme)
        .aria_toggled(Toggled::from(is_on))
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .min_h(CONTROL_HEIGHT)
        // The border of the control is outside the column of the texts.
        .mx(px(-1.))
        .rounded(px(6.))
        .on_click(move |_, window, cx| on_change(!is_on, window, cx))
        .child(label)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .when(is_on, |this| this.justify_end())
                .w(TRACK.width)
                .h(TRACK.height)
                .p(px(2.))
                .rounded_full()
                .bg(track)
                .child(div().size(KNOB).rounded_full().bg(knob)),
        )
}

/// Creates a line between two sections.
pub fn divider(theme: &Theme) -> Div {
    div().flex_none().w_full().h(px(1.)).bg(theme.border)
}

/// Returns the content for the `tooltip` method of an element, which shows
/// `text` next to the pointer.
pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tooltip(text.clone())).into()
}

/// A short explanation next to the pointer.
struct Tooltip(SharedString);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        floating(cx.theme())
            .max_w(TOOLTIP_WIDTH)
            .px_2()
            .py_1()
            .text_size(NOTE_SIZE)
            .child(self.0.clone())
    }
}

/// Creates a surface that appears above other content.
pub fn floating(theme: &Theme) -> Div {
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
