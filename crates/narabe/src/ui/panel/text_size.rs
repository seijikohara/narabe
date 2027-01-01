//! The control for the size of the texts on a display.
//!
//! Each step is a letter in the size that a body text has on the display after
//! the change. The user can compare the steps before a click, because the letters
//! and the sample have their real sizes.

use std::rc::Rc;

use gpui_kit::{
    App, Bounds, Context, Div, Hsla, KeyDownEvent, Pixels, Role, SharedString, TextAlign, TextRun,
    Toggled, canvas, component::ActiveTheme as _, div, fill, point, prelude::*, px, size, text,
    transparent_black,
};
use narabe_core::{DesktopSize, Display, SizeRange};

use crate::{
    theme::tabular_digits,
    ui::components::{note, section_title},
};

use super::{
    Panel,
    menu::{MenuButton, MenuItem},
};

/// The size of a body text of macOS in points.
const BODY_TEXT: f64 = 13.;
/// The height of a capital letter of the system font as a part of its size.
const CAPITAL_HEIGHT: f64 = 0.705;
/// The largest letter that the row of steps shows completely.
const MAXIMUM_LETTER: Pixels = px(44.);
/// The height of the row of steps.
const STEPS_HEIGHT: Pixels = px(48.);
/// The distance between the letters and the lower edge of their row.
const STEPS_BASELINE: Pixels = px(12.);
const SAMPLE_HEIGHT: Pixels = px(60.);
/// The distance between the sample and the lower edge of its area.
const SAMPLE_BASELINE: Pixels = px(18.);
/// The space on the right side of the sample for the height of its letters.
const HEIGHT_COLUMN: Pixels = px(96.);
const SAMPLE: &str = "Easy to read?";
/// The remark for a size without two pixels for each point.
const LOW_RESOLUTION: &str = "Low resolution";

impl Panel {
    /// Returns the width of a point in millimeters on the display with the panel.
    fn point_width(&self, cx: &App) -> Option<f64> {
        let desktop = self.desktop.read(cx);
        let display = self
            .display_id
            .and_then(|id| desktop.display_with_id(id))
            .or_else(|| desktop.main_display())?;
        display.millimeters_per_point(display.placement.mode.size)
    }

    /// Returns the font size at which the panel shows a body text of another
    /// display as large as that display does.
    pub(super) fn real_size(
        &self,
        display: &Display,
        desktop_size: DesktopSize,
        cx: &App,
    ) -> Option<Pixels> {
        let real = display.millimeters_per_point(desktop_size)?;
        Some(px((BODY_TEXT * real / self.point_width(cx)?) as f32))
    }

    pub(super) fn text_size(&self, display: &Display, cx: &mut Context<Self>) -> Div {
        let sizes = display.sizes(SizeRange::Recommended);
        let has_choice = sizes.len() > 1;
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(section_title("Text size").flex_1())
                    .child(Self::size_menu(display, cx))
                    .children(Self::rate_menu(display, cx)),
            )
            .when(has_choice, |this| {
                this.child(self.steps(display, sizes, cx)).child(
                    div()
                        .flex()
                        .justify_between()
                        .child(note("Larger text", cx))
                        .child(note("More space", cx)),
                )
            })
            .child(self.sample(display, cx).mt_2())
            .children(self.size_form(display, cx))
    }

    /// Creates the row of letters.
    ///
    /// The radio group of the library shows a text next to each circle. It has no
    /// preview, which the pointer and the arrow keys show here before a change.
    fn steps(
        &self,
        display: &Display,
        sizes: Vec<DesktopSize>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let current = display.placement.mode.size;
        let key = display.key.clone();
        let shown = self.preview.unwrap_or(current);
        let hover = cx.theme().accent;
        let steps: Vec<_> = sizes
            .iter()
            .enumerate()
            .map(|(index, &step)| {
                let is_current = step == current;
                let color = if is_current {
                    cx.theme().primary
                } else {
                    cx.theme().foreground
                };
                let letter = self
                    .real_size(display, step, cx)
                    // A display without a size still shows the proportions.
                    .unwrap_or_else(|| {
                        let ratio = f64::from(current.width) / f64::from(step.width.max(1));
                        px((BODY_TEXT * ratio) as f32)
                    })
                    .min(MAXIMUM_LETTER);
                let key = key.clone();
                div()
                    // Two sizes can have the same width.
                    .id(("step", index))
                    .role(Role::RadioButton)
                    .aria_label(size_name(step))
                    .aria_toggled(Toggled::from(is_current))
                    .debug_selector(move || format!("step {}", step.width))
                    .relative()
                    .flex_1()
                    .h_full()
                    .rounded(px(6.))
                    .when(step == shown, |this| this.bg(hover))
                    .hover(move |style| style.bg(hover))
                    .active(|style| style.opacity(0.7))
                    .on_hover(cx.listener(move |this, is_hovered, _, cx| {
                        if *is_hovered {
                            this.preview = Some(step);
                        } else if this.preview == Some(step) {
                            this.preview = None;
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.preview = None;
                        this.desktop
                            .update(cx, |desktop, cx| desktop.set_size(&key, step, cx));
                    }))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top_0()
                            .bottom(STEPS_BASELINE)
                            .child(baseline_text("A".into(), letter, color, TextAlign::Center)),
                    )
                    .when(is_current, |this| {
                        // The mark shows the selection without its color.
                        this.child(
                            div()
                                .absolute()
                                .bottom(px(4.))
                                .left_0()
                                .right_0()
                                .flex()
                                .justify_center()
                                .child(div().size(px(4.)).rounded_full().bg(cx.theme().primary)),
                        )
                    })
            })
            .collect();
        let sizes: Rc<[DesktopSize]> = sizes.into();
        let focus_ring = cx.theme().ring;
        div()
            .id("steps")
            // The tests find the row by its name.
            .debug_selector(|| "Text size".to_owned())
            .role(Role::RadioGroup)
            .aria_label("Text size")
            .tab_index(0)
            .border_1()
            .border_color(transparent_black())
            .focus_visible(move |style| style.border_color(focus_ring))
            .relative()
            .flex()
            .h(STEPS_HEIGHT)
            .rounded(px(6.))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                this.on_step_key(event, &sizes, current, &key, cx);
            }))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(STEPS_BASELINE)
                    .h(px(1.))
                    .bg(cx.theme().border),
            )
            .children(steps)
    }

    /// The arrow keys show another size in the sample. Return and Space apply it.
    fn on_step_key(
        &mut self,
        event: &KeyDownEvent,
        sizes: &[DesktopSize],
        current: DesktopSize,
        key: &narabe_core::DisplayKey,
        cx: &mut Context<Self>,
    ) {
        let shown = self.preview.unwrap_or(current);
        let index = sizes.iter().position(|size| *size == shown).unwrap_or(0);
        let next = match event.keystroke.key.as_str() {
            "left" | "down" => index.saturating_sub(1),
            "right" | "up" => (index + 1).min(sizes.len() - 1),
            "enter" | "space" => {
                self.preview = None;
                self.desktop
                    .update(cx, |desktop, cx| desktop.set_size(key, shown, cx));
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        self.preview = Some(sizes[next]);
        cx.stop_propagation();
        cx.notify();
    }

    /// Creates the area with a text in its real size.
    fn sample(&self, display: &Display, cx: &mut Context<Self>) -> Div {
        let size_button = self.size_button(display, cx);
        let current = display.placement.mode.size;
        let shown = self.preview.unwrap_or(current);
        let (Some(font_size), Some(real), Some(now)) = (
            self.real_size(display, shown, cx),
            display.millimeters_per_point(shown),
            display.millimeters_per_point(current),
        ) else {
            let reason = if display.physical_size.is_none() {
                "This display does not report its physical size, so Narabe cannot show a text in \
                 its real size."
            } else {
                "The display with the panel does not report its physical size. Select it, and \
                 enter its size."
            };
            return div()
                .flex()
                .items_center()
                .gap_2()
                .child(note(reason, cx).flex_1().min_w_0())
                .children(size_button);
        };
        let height = |real: f64| format!("{:.1} mm", real * BODY_TEXT * CAPITAL_HEIGHT);
        let is_preview = shown != current;
        let title = if is_preview {
            size_name(shown)
        } else {
            "At its real size on this display".to_owned()
        };
        let comparison = is_preview.then(|| note(format!("now {}", height(now)), cx));
        let capital = font_size * CAPITAL_HEIGHT as f32;
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .relative()
                    .h(SAMPLE_HEIGHT)
                    .overflow_hidden()
                    .rounded(px(10.))
                    .bg(cx.theme().group_box)
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(guides(
                        capital,
                        cx.theme().border,
                        cx.theme().muted_foreground,
                    ))
                    .child(
                        div()
                            .absolute()
                            .left(px(12.))
                            .right(HEIGHT_COLUMN)
                            .top_0()
                            .bottom_0()
                            .pb(SAMPLE_BASELINE)
                            .overflow_hidden()
                            .child(baseline_text(
                                SAMPLE.into(),
                                font_size,
                                cx.theme().foreground,
                                TextAlign::Left,
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .right(px(10.))
                            .top_0()
                            .bottom_0()
                            .flex()
                            .flex_col()
                            .justify_center()
                            .items_end()
                            .font_features(tabular_digits())
                            .child(text!(height(real)))
                            .children(comparison),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .font_features(tabular_digits())
                    .child(note(title, cx))
                    .children(size_button),
            )
    }

    fn size_menu(display: &Display, cx: &Context<Self>) -> MenuButton {
        let current = display.placement.mode.size;
        let items = display
            .sizes(SizeRange::All)
            .into_iter()
            .map(|size| {
                let key = display.key.clone();
                MenuItem::new(size.to_string(), size == current, move |this, cx| {
                    this.desktop
                        .update(cx, |desktop, cx| desktop.set_size(&key, size, cx));
                })
                .note((!size.is_sharp()).then_some(LOW_RESOLUTION))
            })
            .collect();
        MenuButton::new("sizes", current.to_string(), "Shows all sizes", items, cx)
    }

    /// Returns `None` if the display has one refresh rate.
    fn rate_menu(display: &Display, cx: &Context<Self>) -> Option<MenuButton> {
        let mode = display.placement.mode;
        let rates = display.refresh_rates(mode.size);
        if rates.len() < 2 {
            return None;
        }
        let items = rates
            .into_iter()
            .map(|refresh_rate| {
                let (key, is_current) = (display.key.clone(), refresh_rate == mode.refresh_rate);
                let mode = narabe_core::ModeKey {
                    refresh_rate,
                    ..mode
                };
                MenuItem::new(refresh_rate.to_string(), is_current, move |this, cx| {
                    this.desktop
                        .update(cx, |desktop, cx| desktop.set_mode(&key, mode, cx));
                })
            })
            .collect();
        let label = mode.refresh_rate.to_string();
        Some(MenuButton::new("rates", label, "Refresh rate", items, cx))
    }
}

/// Returns the size, and whether its texts are less sharp.
fn size_name(size: DesktopSize) -> String {
    if size.is_sharp() {
        size.to_string()
    } else {
        format!("{size}, {}", LOW_RESOLUTION.to_lowercase())
    }
}

/// Creates a text whose baseline is the lower edge of its parent. The usual
/// layout centers a line, so letters of different sizes have no common baseline.
pub fn baseline_text(
    text: SharedString,
    font_size: Pixels,
    color: Hsla,
    align: TextAlign,
) -> impl IntoElement {
    canvas(
        move |_, window, _| {
            let run = TextRun {
                len: text.len(),
                font: window.text_style().font(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_line(text, font_size, &[run], None)
        },
        move |bounds, line, window, cx| {
            let origin = point(bounds.left(), bounds.bottom() - line.ascent);
            let height = line.ascent + line.descent;
            let width = Some(bounds.size.width);
            if let Err(error) = line.paint(origin, height, align, width, window, cx) {
                log::error!("Cannot draw a sample: {error:#}");
            }
        },
    )
    .size_full()
}

/// Draws the lines above and below the capital letters of the sample, and a mark
/// for their distance.
fn guides(capital: Pixels, color: Hsla, mark: Hsla) -> impl IntoElement {
    const TICK: Pixels = px(5.);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let baseline = bounds.bottom() - SAMPLE_BASELINE;
            let line = px(1.);
            let x = bounds.right() - HEIGHT_COLUMN + TICK;
            for y in [baseline, baseline - capital - line] {
                let guide = size(bounds.size.width, line);
                window.paint_quad(fill(Bounds::new(point(bounds.left(), y), guide), color));
                let tick = point(x - TICK / 2., y);
                window.paint_quad(fill(Bounds::new(tick, size(TICK + line, line)), mark));
            }
            let top = point(x, baseline - capital);
            window.paint_quad(fill(Bounds::new(top, size(line, capital)), mark));
        },
    )
    .absolute()
    .inset_0()
}
