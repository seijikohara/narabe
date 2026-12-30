//! Colors of the user interface.
//!
//! The name of the app means "put side by side". The panel is a drawing table: a
//! cool, neutral surface with thin lines, on which the displays are the drawing.
//! The blue is hanada, a traditional color of indigo dye. It marks the selected
//! display and every control that changes it.

use gpui::{App, Context, FontFeatures, Global, Hsla, Subscription, Window, WindowAppearance, rgb};

/// The colors of one appearance.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// The background of windows.
    pub panel: Hsla,
    /// The background of the panel in the menu bar. The windows behind it are
    /// visible through it.
    pub glass: Hsla,
    /// The background of groups on a window.
    pub raised: Hsla,
    /// The background of controls.
    pub control: Hsla,
    /// The background of the selected part of a control.
    pub selection: Hsla,
    /// The background of a control below the pointer.
    pub hover: Hsla,
    /// The background of tooltips and messages.
    pub floating: Hsla,
    pub border: Hsla,
    /// The part of a slider or a switch that is off. It is visible on the panel
    /// without another mark.
    pub track: Hsla,
    /// The part of a slider that the pointer moves.
    pub knob: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    /// Marks the selected display, and the most important button.
    pub accent: Hsla,
    /// The text on the accent color.
    pub on_accent: Hsla,
    pub focus_ring: Hsla,
    pub critical: Hsla,
    pub shadow: Hsla,
}

impl Global for Theme {}

impl Theme {
    /// Returns the theme that matches the appearance of macOS.
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    pub fn dark() -> Self {
        Self {
            panel: color(0x1C_21_26),
            glass: color(0x1C_21_26).opacity(0.9),
            raised: color(0xE4_ED_F2).opacity(0.05),
            control: color(0xE4_ED_F2).opacity(0.1),
            selection: color(0x4C_57_61),
            hover: color(0xE4_ED_F2).opacity(0.08),
            floating: color(0x2C_33_3A),
            border: color(0xE4_ED_F2).opacity(0.12),
            track: color(0x6F_7E_8A),
            knob: color(0xF4_F8_FA),
            text: color(0xEC_F1_F4),
            text_muted: color(0xA1_AE_B8),
            accent: color(0x5F_B6_E3),
            on_accent: color(0x08_1C_28),
            focus_ring: color(0x8F_CF_F0),
            critical: color(0xF5_84_7C),
            shadow: gpui::black().opacity(0.45),
        }
    }

    pub fn light() -> Self {
        Self {
            panel: color(0xF3_F6_F8),
            glass: color(0xF3_F6_F8).opacity(0.9),
            raised: color(0xFF_FF_FF).opacity(0.75),
            control: color(0x17_2A_36).opacity(0.07),
            selection: color(0xFF_FF_FF),
            hover: color(0x17_2A_36).opacity(0.05),
            floating: color(0xFF_FF_FF),
            border: color(0x17_2A_36).opacity(0.12),
            track: color(0x7E_8F_9B),
            knob: color(0xFF_FF_FF),
            text: color(0x17_2A_36),
            text_muted: color(0x50_61_6D),
            accent: color(0x1B_6F_A8),
            on_accent: color(0xFF_FF_FF),
            focus_ring: color(0x2E_86_C1),
            critical: color(0xBD_26_2C),
            shadow: color(0x17_2A_36).opacity(0.22),
        }
    }
}

/// Access to the current theme.
pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

/// Keeps the theme in step with the appearance of macOS. The root view of every
/// window needs a subscription, because macOS reports the change to each window.
pub fn follow_appearance<T: 'static>(window: &mut Window, cx: &mut Context<T>) -> Subscription {
    cx.observe_window_appearance(window, |_, window, cx| {
        let theme = Theme::for_appearance(window.appearance());
        if *cx.theme() != theme {
            cx.set_global(theme);
            cx.refresh_windows();
        }
    })
}

/// Gives every digit the same width, so changing values do not shift.
pub fn tabular_digits() -> FontFeatures {
    FontFeatures(std::sync::Arc::new(vec![("tnum".to_owned(), 1)]))
}

fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

#[cfg(test)]
mod tests {
    use gpui::Rgba;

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

    #[test]
    fn texts_and_controls_are_visible() {
        for theme in [Theme::dark(), Theme::light()] {
            let control = theme.panel.blend(theme.control);
            for (color, background, minimum) in [
                (theme.text, theme.panel, MIN_TEXT_CONTRAST),
                (theme.text_muted, theme.panel, MIN_TEXT_CONTRAST),
                (theme.text_muted, theme.floating, MIN_TEXT_CONTRAST),
                (theme.critical, theme.panel, MIN_TEXT_CONTRAST),
                (theme.accent, theme.panel, MIN_TEXT_CONTRAST),
                (theme.on_accent, theme.accent, MIN_TEXT_CONTRAST),
                (theme.text, control, MIN_TEXT_CONTRAST),
                (theme.text_muted, control, MIN_TEXT_CONTRAST),
                (theme.text, theme.selection, MIN_TEXT_CONTRAST),
                (theme.text, theme.floating, MIN_TEXT_CONTRAST),
                (theme.accent, control, MIN_CONTROL_CONTRAST),
                (theme.focus_ring, theme.panel, MIN_CONTROL_CONTRAST),
                (theme.track, theme.panel, MIN_CONTROL_CONTRAST),
            ] {
                let contrast = contrast(color, background);
                assert!(contrast >= minimum, "{color} on {background}: {contrast}");
            }
        }
    }
}
