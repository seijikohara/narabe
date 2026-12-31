//! The colors and the text sizes of the user interface.
//!
//! The name of the app means "put side by side". The panel is a drawing table: a
//! cool, neutral surface with thin lines, on which the displays are the drawing.
//! The blue is hanada, a traditional color of indigo dye. It marks the selected
//! display and every control that changes it.
//!
//! The file `theme.json` contains the colors of the components.

use std::{rc::Rc, sync::Arc};

use gpui_kit::{
    App, Context, FontFeatures, Global, Hsla, Rems, Subscription, Window, WindowAppearance,
    component::{ActiveTheme as _, Theme, ThemeConfig, ThemeMode, ThemeSet},
    rems,
};

/// The text size of titles.
pub const TITLE: Rems = rems(0.8125);
/// The text size of controls and lists.
pub const BODY: Rems = rems(0.78125);
/// The text size of secondary information.
pub const CAPTION: Rems = rems(0.71875);

const THEMES: &str = include_str!("../assets/theme.json");
/// The opacity of the panel in the menu bar and of the question after a change.
const GLASS_OPACITY: f32 = 0.9;

/// The themes of the light and the dark appearance.
struct Themes {
    light: Rc<ThemeConfig>,
    dark: Rc<ThemeConfig>,
}

impl Global for Themes {}

/// Installs the colors that match the appearance of macOS.
///
/// Call the function once, after `gpui_kit::init`.
pub fn init(cx: &mut App) {
    let (light, dark) = load();
    cx.set_global(Themes {
        light: Rc::new(light),
        dark: Rc::new(dark),
    });
    apply(cx.window_appearance(), cx);
}

/// Changes the colors to an appearance.
pub fn apply(appearance: WindowAppearance, cx: &mut App) {
    let themes = cx.global::<Themes>();
    let (light, dark) = (themes.light.clone(), themes.dark.clone());
    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
    });
    Theme::change(appearance, None, cx);
}

fn load() -> (ThemeConfig, ThemeConfig) {
    let set: ThemeSet = serde_json::from_str(THEMES).expect("the embedded themes are valid");
    let find = |mode| {
        set.themes
            .iter()
            .find(|theme| theme.mode == mode)
            .expect("the file contains both themes")
            .clone()
    };
    (find(ThemeMode::Light), find(ThemeMode::Dark))
}

/// Keeps the colors in step with the appearance of macOS. The root view of every
/// window needs a subscription, because macOS reports the change to each window.
pub fn follow_appearance<T: 'static>(window: &mut Window, cx: &mut Context<T>) -> Subscription {
    cx.observe_window_appearance(window, |_, window, cx| {
        let appearance = window.appearance();
        if ThemeMode::from(appearance) != cx.theme().mode {
            apply(appearance, cx);
        }
    })
}

/// Returns the background of the panel in the menu bar and of the question after
/// a change. The windows behind them are visible through it.
pub fn glass(cx: &App) -> Hsla {
    cx.theme().background.opacity(GLASS_OPACITY)
}

/// Gives every digit the same width, so changing values do not shift.
pub fn tabular_digits() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_owned(), 1)]))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Rgba, TestAppContext};

    use super::*;

    /// The contrast that WCAG 2 requires for small text.
    const MIN_TEXT_CONTRAST: f32 = 4.5;
    /// The contrast that WCAG 2 requires for large text and controls.
    const MIN_CONTROL_CONTRAST: f32 = 3.;

    fn luminance(color: Hsla) -> f32 {
        let Rgba { r, g, b, .. } = color.into();
        let [r, g, b] = [r, g, b].map(|channel| {
            if channel <= 0.040_45 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[gpui_kit::test]
    fn texts_and_controls_are_visible(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            init(cx);
            for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
                apply(appearance, cx);
                let theme = cx.theme();
                let window = theme.background;
                let [group, control, pressed, sidebar] = [
                    theme.group_box,
                    theme.secondary,
                    theme.secondary_active,
                    theme.sidebar,
                ]
                .map(|color| window.blend(color));
                for (color, background, minimum) in [
                    (theme.foreground, window, MIN_TEXT_CONTRAST),
                    (theme.muted_foreground, window, MIN_TEXT_CONTRAST),
                    (theme.muted_foreground, group, MIN_TEXT_CONTRAST),
                    (theme.muted_foreground, control, MIN_TEXT_CONTRAST),
                    (theme.muted_foreground, theme.popover, MIN_TEXT_CONTRAST),
                    (theme.popover_foreground, theme.popover, MIN_TEXT_CONTRAST),
                    (theme.secondary_foreground, pressed, MIN_TEXT_CONTRAST),
                    (
                        theme.sidebar_accent_foreground,
                        sidebar.blend(theme.sidebar_accent),
                        MIN_TEXT_CONTRAST,
                    ),
                    (theme.danger, window, MIN_TEXT_CONTRAST),
                    (theme.danger_foreground, theme.danger, MIN_TEXT_CONTRAST),
                    (theme.primary, window, MIN_TEXT_CONTRAST),
                    (theme.primary_foreground, theme.primary, MIN_TEXT_CONTRAST),
                    (
                        theme.primary_foreground,
                        theme.primary_hover,
                        MIN_TEXT_CONTRAST,
                    ),
                    (
                        theme.primary_foreground,
                        theme.primary_active,
                        MIN_TEXT_CONTRAST,
                    ),
                    (theme.primary, control, MIN_CONTROL_CONTRAST),
                    (theme.ring, window, MIN_CONTROL_CONTRAST),
                    (theme.input, window, MIN_CONTROL_CONTRAST),
                    (theme.slider_bar, window, MIN_CONTROL_CONTRAST),
                    (theme.switch, window, MIN_CONTROL_CONTRAST),
                    (theme.switch_thumb, theme.switch, MIN_CONTROL_CONTRAST),
                ] {
                    let contrast = contrast(color, background);
                    assert!(
                        contrast >= minimum,
                        "{appearance:?}: {color} on {background}: {contrast}"
                    );
                }
            }
        });
    }
}
