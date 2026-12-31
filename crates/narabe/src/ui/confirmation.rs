//! The question whether the user can read all displays after a change.
//!
//! The question appears on every display. The user can therefore answer it, even
//! if one display shows no image.

use gpui_kit::{
    App, Bounds, Context, DisplayId, FocusHandle, FontWeight, Global, Hsla, PathBuilder, Pixels,
    Render, Size, Subscription, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowKind, WindowOptions,
    base::Root,
    canvas,
    component::{ActiveTheme as _, button::ButtonVariants as _},
    div, point,
    prelude::*,
    px, size, transparent_black,
};
use narabe_core::{Phase, TRIAL_TIME, Trial};

use crate::{
    actions::CloseWindow,
    desktop::Desktop,
    theme::{TITLE, follow_appearance, glass, tabular_digits},
    ui::components::{button, note, section_title, window_root},
    windows,
};

pub const SIZE: Size<Pixels> = size(px(380.), px(128.));
/// The diameter of the arc that shows the remaining time.
const ARC_SIZE: Pixels = px(44.);
const ARC_WIDTH: Pixels = px(3.);

/// Explains why a command is not available during a trial.
pub const ANSWER_FIRST: &str = "First, keep or revert the new arrangement";

/// A display on which the question appears.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    display: DisplayId,
    bounds: Bounds<Pixels>,
}

/// A question on a display.
#[derive(Debug, PartialEq)]
struct Question<W> {
    place: Place,
    /// The window, after the framework created it.
    window: Option<W>,
}

/// The questions on the displays.
#[derive(Default)]
struct Open(Vec<Question<WindowHandle<Root>>>);

impl Global for Open {}

pub struct Confirmation {
    /// The focus is on "Keep", so Return keeps the arrangement.
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

/// Shows the question on every display during a trial, and removes all other
/// questions. A visible question stays open, so it keeps the keyboard focus.
pub fn update(cx: &mut App) {
    let has_question = Desktop::shared(cx)
        .read(cx)
        .trial()
        .is_some_and(|trial| trial.phase() != Phase::Waiting);
    let displays = if has_question {
        cx.displays()
    } else {
        Vec::new()
    };
    let places = displays.into_iter().map(|display| Place {
        display: display.id(),
        bounds: display.bounds(),
    });
    let open = std::mem::take(cx.default_global::<Open>()).0;
    let (questions, outdated, new) = compare(open, places, |question| {
        question.window.is_none_or(|window| {
            let display = window.update(cx, |_, window, cx| window.display(cx));
            let display = display.ok().flatten();
            display.is_some_and(|display| display.id() == question.place.display)
        })
    });
    cx.default_global::<Open>().0 = questions;
    for window in outdated {
        windows::close(window, cx);
    }
    for place in new {
        open_window(place, cx);
    }
}

/// Returns the questions that stay and the new ones, the windows that must close,
/// and the places that need a window.
///
/// A window that opened before the end of a change can be on another display than
/// its question. `is_visible` returns false for it.
fn compare<W>(
    open: Vec<Question<W>>,
    places: impl Iterator<Item = Place>,
    mut is_visible: impl FnMut(&Question<W>) -> bool,
) -> (Vec<Question<W>>, Vec<W>, Vec<Place>) {
    let places: Vec<_> = places.collect();
    let (mut questions, outdated): (Vec<_>, Vec<_>) = open
        .into_iter()
        .partition(|question| places.contains(&question.place) && is_visible(question));
    let new: Vec<_> = places
        .into_iter()
        .filter(|place| !questions.iter().any(|question| question.place == *place))
        .collect();
    questions.extend(new.iter().map(|place| Question {
        place: *place,
        window: None,
    }));
    let outdated = outdated.into_iter().filter_map(|question| question.window);
    (questions, outdated.collect(), new)
}

fn open_window(place: Place, cx: &mut App) {
    let available = place.bounds.size;
    let origin = point(
        (available.width - SIZE.width) / 2.,
        (available.height - SIZE.height) / 3.,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, SIZE))),
        titlebar: None,
        kind: WindowKind::PopUp,
        display_id: Some(place.display),
        is_movable: false,
        is_resizable: false,
        window_background: WindowBackgroundAppearance::Blurred,
        ..WindowOptions::default()
    };
    let window = cx.open_window(options, |window, cx| {
        let view = cx.new(|cx| Confirmation::new(window, cx));
        // The question has its own translucent background.
        cx.new(|cx| Root::new(view, window, cx).bg(transparent_black()))
    });
    cx.spawn(async move |cx| {
        let result = window.await;
        let window = result
            .inspect_err(|error| log::error!("Cannot show the question: {error}"))
            .ok();
        cx.update(|cx| on_window(place, window, cx));
    })
    .detach();
}

/// Continues after the framework created the window of a question. `None` is a
/// failure.
fn on_window(place: Place, window: Option<WindowHandle<Root>>, cx: &mut App) {
    let questions = &mut cx.default_global::<Open>().0;
    let index = questions
        .iter()
        .position(|question| question.place == place && question.window.is_none());
    match (index, window) {
        (Some(index), Some(window)) => questions[index].window = Some(window),
        // The next report of macOS starts another attempt.
        (Some(index), None) => {
            questions.remove(index);
        }
        // The trial ended, or the display moved.
        (None, Some(window)) => windows::close(window, cx),
        (None, None) => {}
    }
}

impl Confirmation {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let desktop = Desktop::shared(cx);
        Self {
            focus,
            _subscriptions: [
                follow_appearance(window, cx),
                cx.observe(&desktop, |_, _, cx| cx.notify()),
            ],
        }
    }
}

impl Render for Confirmation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        let desktop = Desktop::shared(cx);
        let trial = desktop.read(cx).trial();
        let seconds = trial.map_or(0, |trial| trial.seconds_left(now));
        let explanation = match trial.map(Trial::phase) {
            Some(Phase::Restoring { .. }) => {
                "macOS rejected the earlier arrangement. Narabe tries again each second."
            }
            Some(Phase::Failed) => {
                "The earlier arrangement did not return. Click Revert to try again."
            }
            None | Some(Phase::Asking { .. } | Phase::Waiting) => {
                "Otherwise, the earlier arrangement returns."
            }
        };
        let part = seconds as f32 / TRIAL_TIME.as_secs_f32();
        let arc = div()
            .relative()
            .flex_none()
            .size(ARC_SIZE)
            .flex()
            .items_center()
            .justify_center()
            .text_size(TITLE)
            .font_weight(FontWeight::SEMIBOLD)
            .font_features(tabular_digits())
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_full()
                    .border(ARC_WIDTH)
                    .border_color(cx.theme().secondary),
            )
            .child(paint_arc(part, cx.theme().primary))
            .child(seconds.to_string());
        window_root(cx)
            .on_action(|_: &CloseWindow, _, cx| {
                Desktop::shared(cx).update(cx, Desktop::revert);
            })
            .bg(glass(cx))
            .flex()
            .flex_col()
            .justify_between()
            .p_4()
            .child(
                div().flex().items_center().gap_4().child(arc).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(section_title("Keep this arrangement?"))
                        .child(note(explanation, cx)),
                ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("revert", "Revert")
                            .outline()
                            .tooltip("Esc")
                            .on_click(|_, _, cx| {
                                Desktop::shared(cx).update(cx, Desktop::revert);
                            }),
                    )
                    .child(
                        button("keep", "Keep")
                            .tooltip("Return")
                            .primary()
                            .track_focus(&self.focus)
                            .on_click(|_, _, cx| {
                                Desktop::shared(cx).update(cx, Desktop::keep);
                            }),
                    ),
            )
    }
}

/// Draws a part of a circle, clockwise from the top.
fn paint_arc(part: f32, color: Hsla) -> impl IntoElement {
    /// The number of lines in a full circle. The corners are not visible.
    const LINES: u32 = 90;
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let radius = (bounds.size.width - ARC_WIDTH) / 2.;
            let count = (part * LINES as f32).round() as u32;
            let mut path = PathBuilder::stroke(ARC_WIDTH);
            for index in 0..=count {
                let angle = index as f32 / LINES as f32 * std::f32::consts::TAU;
                let position = bounds.center() + point(radius * angle.sin(), -radius * angle.cos());
                if index == 0 {
                    path.move_to(position);
                } else {
                    path.line_to(position);
                }
            }
            match path.build() {
                Ok(path) if count > 0 => window.paint_path(path, color),
                Ok(_) => {}
                Err(error) => log::error!("Cannot draw the remaining time: {error}"),
            }
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(display: u64, width: f32) -> Place {
        Place {
            display: DisplayId::new(display),
            bounds: Bounds::new(point(px(0.), px(0.)), size(px(width), px(1_000.))),
        }
    }

    fn question(place: Place, window: Option<&'static str>) -> Question<&'static str> {
        Question { place, window }
    }

    #[test]
    fn the_questions_follow_the_displays() {
        let (same, gone, resized) = (place(1, 1_000.), place(2, 1_000.), place(3, 1_000.));
        let (larger, connected) = (place(3, 2_000.), place(4, 1_000.));
        let open = vec![
            question(same, Some("same")),
            question(gone, Some("gone")),
            question(resized, Some("resized")),
        ];
        let places = [same, larger, connected];
        let (questions, outdated, new) = compare(open, places.into_iter(), |_| true);
        assert_eq!(outdated, ["gone", "resized"]);
        assert_eq!(new, [larger, connected]);
        let expected = [
            question(same, Some("same")),
            question(larger, None),
            question(connected, None),
        ];
        assert_eq!(questions, expected);

        // The windows do not exist yet, so another report opens no second window.
        let (questions, outdated, new) = compare(questions, places.into_iter(), |_| true);
        assert_eq!(
            (questions, outdated, new),
            (expected.into(), vec![], vec![])
        );
    }

    #[test]
    fn a_window_on_another_display_opens_again() {
        let place = place(1, 1_000.);
        let open = vec![question(place, Some("wrong display"))];
        let (questions, outdated, new) = compare(open, [place].into_iter(), |_| false);
        assert_eq!(questions, [question(place, None)]);
        assert_eq!((outdated, new), (vec!["wrong display"], vec![place]));
    }

    #[test]
    fn no_question_stays_after_the_trial() {
        let open = vec![
            question(place(1, 1_000.), Some("visible")),
            question(place(2, 1_000.), None),
        ];
        let (questions, outdated, new) = compare(open, std::iter::empty(), |_| true);
        assert_eq!(
            (questions, outdated, new),
            (vec![], vec!["visible"], vec![])
        );
    }
}
