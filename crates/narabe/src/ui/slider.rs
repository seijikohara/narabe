//! A control for a value between 0 and 1.

use std::rc::Rc;

use gpui_kit::{
    App, Bounds, DispatchPhase, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Role, SharedString, Window, canvas, component::ActiveTheme as _, div,
    prelude::*, px, relative,
};

use crate::ui::components::control;

const HEIGHT: Pixels = px(24.);
const TRACK_HEIGHT: Pixels = px(4.);
const KNOB: Pixels = px(16.);

type ChangeHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// A slider. It fills the width of its parent.
#[derive(IntoElement)]
pub struct Slider {
    label: SharedString,
    value: Option<f32>,
    step: f32,
    on_change: ChangeHandler,
}

impl Slider {
    /// Creates a slider. The arrow keys change the value by `step`. A slider
    /// without a value is disabled.
    pub fn new(
        label: impl Into<SharedString>,
        value: Option<f32>,
        step: f32,
        on_change: impl Fn(f32, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            value,
            step,
            on_change: Rc::new(on_change),
        }
    }
}

/// Returns the value for a position of the pointer.
fn value_at(x: Pixels, bounds: Bounds<Pixels>) -> f32 {
    let way = bounds.size.width - KNOB;
    if way <= px(0.) {
        return 0.;
    }
    ((x - bounds.left() - KNOB / 2.) / way).clamp(0., 1.)
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let is_dragged = window.use_keyed_state(self.label.clone(), cx, |_, _| false);
        let theme = cx.theme();
        let (value, is_enabled) = (self.value.unwrap_or_default(), self.value.is_some());
        let (step, on_change) = (self.step, self.on_change);
        let on_key = on_change.clone();
        let fill = theme.muted_foreground;
        let knob = div()
            .absolute()
            .left(relative(value))
            .size(KNOB)
            .rounded_full()
            .bg(theme.slider_thumb)
            .border_1()
            .border_color(theme.border)
            .shadow_sm();
        control(self.label.clone(), Role::Slider, self.label, theme)
            .aria_numeric_value(f64::from(value * 100.).round())
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .relative()
            .flex()
            .flex_1()
            .items_center()
            .h(HEIGHT)
            .rounded(px(6.))
            .when(!is_enabled, |this| this.opacity(0.4))
            .child(
                div()
                    .w_full()
                    .h(TRACK_HEIGHT)
                    .rounded_full()
                    .bg(theme.switch.opacity(0.35))
                    .when(is_enabled, |this| {
                        this.child(div().h_full().w(relative(value)).rounded_full().bg(fill))
                    }),
            )
            .when(is_enabled, |this| {
                this.child(
                    // The left edge of the knob moves in this area.
                    div()
                        .absolute()
                        .inset_0()
                        .right(KNOB)
                        .flex()
                        .items_center()
                        .child(knob),
                )
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let value = match event.keystroke.key.as_str() {
                        "left" | "down" => value - step,
                        "right" | "up" => value + step,
                        "home" => 0.,
                        "end" => 1.,
                        _ => return,
                    };
                    cx.stop_propagation();
                    on_key(value.clamp(0., 1.), window, cx);
                })
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _| {
                            let (dragged, change) = (is_dragged.clone(), on_change.clone());
                            window.on_mouse_event(
                                move |event: &MouseDownEvent, phase, window, cx| {
                                    let is_on_slider = event.button == MouseButton::Left
                                        && bounds.contains(&event.position);
                                    // A menu in front of the slider gets the event first.
                                    if phase == DispatchPhase::Bubble && is_on_slider {
                                        dragged.write(cx, true);
                                        change(value_at(event.position.x, bounds), window, cx);
                                    }
                                },
                            );
                            let (dragged, change) = (is_dragged.clone(), on_change);
                            window.on_mouse_event(
                                move |event: &MouseMoveEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Bubble
                                        && event.dragging()
                                        && *dragged.read(cx)
                                    {
                                        change(value_at(event.position.x, bounds), window, cx);
                                    }
                                },
                            );
                            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                                if phase == DispatchPhase::Capture && *is_dragged.read(cx) {
                                    is_dragged.write(cx, false);
                                }
                            });
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, size};

    use super::*;

    #[test]
    fn the_knob_is_below_the_pointer() {
        let bounds = Bounds::new(point(px(20.), px(0.)), size(px(116.), HEIGHT));
        for (x, value) in [(0., 0.), (28., 0.), (78., 0.5), (128., 1.), (900., 1.)] {
            assert_eq!(value_at(px(x), bounds), value, "{x}");
        }
        assert_eq!(value_at(px(5.), Bounds::default()), 0.);
    }
}
