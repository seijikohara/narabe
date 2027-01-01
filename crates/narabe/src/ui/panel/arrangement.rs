//! The drawing of the displays in the panel.
//!
//! The drawing has the real proportions of the displays. The sheet below it has a
//! grid of ten centimeters. Each display contains a letter in the size that a
//! text has there now, so the user sees which displays match.
//!
//! The library has no component for a drawing whose parts the user moves.

use std::collections::BTreeSet;

use gpui_kit::{
    App, Bounds, Context, DispatchPhase, Hsla, KeyDownEvent, MouseButton, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Role, Toggled, Window, canvas,
    component::{
        ActiveTheme as _, Sizable as _,
        button::{Button, ButtonVariants as _},
    },
    div, fill, point,
    prelude::*,
    px, size, text,
};
use narabe_core::{Display, DisplayKey, Layout, Side};

use crate::{
    desktop::Desktop,
    theme::CAPTION,
    ui::components::{control_text, explained, tooltip},
};

use super::{
    Panel, SIZE,
    drawing::{Area, Drawing, Move, neighbor},
    text_size::baseline_text,
};

/// The height of the drawing.
const HEIGHT: Pixels = px(164.);
/// The height for a single display, which cannot move.
const SINGLE_HEIGHT: Pixels = px(116.);
/// The distance between the displays and the edges of the drawing.
const MARGIN: f64 = 16.;
/// The space for the dimension line below the displays.
const DIMENSION_HEIGHT: f64 = 26.;
/// The largest scale in pixels per millimeter. A single MacBook does not fill the
/// panel.
const MAXIMUM_SCALE: f64 = 0.36;
/// The distance between the lines of the grid in millimeters.
const GRID: f64 = 100.;
/// The space between two displays, so that each one has a visible edge.
const GAP: Pixels = px(2.);
/// The distance after which a press becomes a drag.
const DRAG_DISTANCE: f64 = 4.;
const MENU_BAR_HEIGHT: Pixels = px(6.);
/// The height of the area that starts a drag of the menu bar.
const MENU_BAR_HANDLE: Pixels = px(12.);
/// The height of the keyboard part of a MacBook.
const BASE_HEIGHT: Pixels = px(4.);
/// The smallest display that has space for its name.
const NAMED_WIDTH: Pixels = px(96.);
/// The way of a display in points for one press of an arrow key.
const STEP: u32 = 20;
/// The way in points with the Shift key.
const SMALL_STEP: u32 = 1;
/// Explains the keys while a display has the focus.
const MOVE_HELP: &str = "Move it with ⌥ and the arrow keys. Add ⇧ for small steps.";
/// Explains the keys while the displays do not have the new arrangement yet.
const DRAFT_HELP: &str = "Press Return to apply the move, or Esc to cancel it.";

/// What the user moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Display,
    /// The mark of the main display.
    MenuBar,
}

/// A press on a display, and the way of the pointer since then.
#[derive(Clone, Debug)]
pub struct Drag {
    key: DisplayKey,
    part: Part,
    start: Point<Pixels>,
    position: Point<Pixels>,
    /// Whether the pointer left the place of the press. A press without a way is
    /// a click.
    is_moving: bool,
}

/// An arrangement that the user prepares with the keyboard. The displays get it
/// when the user presses Return.
#[derive(Clone, Debug)]
pub struct Draft {
    /// The arrangement of the displays at the first press of a key.
    before: Layout,
    layout: Layout,
    /// The displays that the user moved.
    moved: BTreeSet<DisplayKey>,
}

/// The state of a display in the drawing.
struct Look {
    bounds: Bounds<Pixels>,
    is_selected: bool,
    is_main: bool,
    /// Whether the display is at a place that it does not have yet. The drawing
    /// shows a dashed border there.
    is_draft: bool,
    /// The name for screen readers.
    name: String,
}

/// Converts millimeters to positions in the drawing.
#[derive(Clone, Copy, Debug)]
struct View {
    /// The number of pixels for each millimeter.
    scale: f64,
    /// The position of the main display, whose corner is at (0, 0).
    origin: (f64, f64),
}

impl View {
    /// Returns the largest view that shows the area.
    fn fit(area: Area, height: Pixels) -> Self {
        let width = f64::from(SIZE.width);
        let height = f64::from(height) - DIMENSION_HEIGHT;
        let scale = ((width - 2. * MARGIN) / area.width)
            .min((height - MARGIN) / area.height)
            .min(MAXIMUM_SCALE);
        Self {
            scale,
            origin: (
                (width - area.width * scale) / 2. - area.x * scale,
                (height + MARGIN / 2. - area.height * scale) / 2. - area.y * scale,
            ),
        }
    }

    fn bounds(&self, area: Area) -> Bounds<Pixels> {
        let to_pixels = |value: f64| px((value * self.scale) as f32);
        Bounds::new(
            point(
                px(self.origin.0 as f32) + to_pixels(area.x),
                px(self.origin.1 as f32) + to_pixels(area.y),
            ),
            size(to_pixels(area.width), to_pixels(area.height)),
        )
    }

    /// Returns the position in millimeters for a position in the drawing.
    fn position(&self, position: Point<Pixels>) -> (f64, f64) {
        (
            (f64::from(position.x) - self.origin.0) / self.scale,
            (f64::from(position.y) - self.origin.1) / self.scale,
        )
    }
}

impl Drag {
    /// Returns the way of the pointer in pixels.
    fn way(&self) -> Point<Pixels> {
        self.position - self.start
    }

    fn is_moving(&self, part: Part) -> bool {
        self.is_moving && self.part == part
    }
}

/// The values that all parts of the drawing need.
struct Sheet<'a> {
    displays: &'a [Display],
    layout: Layout,
    drawing: Drawing,
    view: View,
    height: Pixels,
}

impl<'a> Sheet<'a> {
    fn new(displays: &'a [Display], layout: Layout) -> Self {
        let drawing = Drawing::of(displays, &layout);
        let height = if drawing.areas().count() > 1 {
            HEIGHT
        } else {
            SINGLE_HEIGHT
        };
        let view = View::fit(drawing.bounds(), height);
        Self {
            displays,
            layout,
            drawing,
            view,
            height,
        }
    }

    /// Returns the arrangement that the drag produces.
    fn moved(&self, drag: &Drag) -> Option<Move> {
        let way = drag.way();
        let distance = (
            f64::from(way.x) / self.view.scale,
            f64::from(way.y) / self.view.scale,
        );
        self.drawing
            .move_by(&drag.key, distance, self.displays, &self.layout)
    }

    /// Returns the display on which the user drops the menu bar. `position` is
    /// relative to the drawing.
    fn drop_target(&self, position: Point<Pixels>) -> Option<&DisplayKey> {
        let (x, y) = self.view.position(position);
        self.drawing.display_at(x, y)
    }
}

impl Panel {
    pub(super) fn arrangement(
        &mut self,
        selected: &DisplayKey,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let displays = self.desktop.read(cx).displays().to_vec();
        for display in &displays {
            self.tiles
                .entry(display.key.clone())
                .or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true));
        }
        let find = |key: &DisplayKey| displays.iter().find(|display| &display.key == key);
        let sheet = Sheet::new(&displays, self.layout(cx));
        let help = self.help(&sheet, window);
        let moved_display = self
            .drag
            .as_ref()
            .filter(|drag| drag.is_moving(Part::Display));
        let end = moved_display.and_then(|drag| sheet.moved(drag));
        let moved_bar = self
            .drag
            .as_ref()
            .filter(|drag| drag.is_moving(Part::MenuBar));
        // The panel is at the upper left corner of the window, so a position in
        // the window is a position in the drawing.
        let bar_target = moved_bar.and_then(|drag| sheet.drop_target(drag.position));
        let main = bar_target.or_else(|| sheet.layout.main()).cloned();
        let shown = end.as_ref().map_or(&sheet.drawing, |end| &end.drawing);

        let mut tiles = Vec::new();
        let mut lifted = None;
        let mut targets = Vec::new();
        for (key, area) in shown.areas() {
            let Some(display) = find(key) else {
                continue;
            };
            let bounds = sheet.view.bounds(area);
            let drag = moved_display.filter(|drag| &drag.key == key);
            let draft = self.draft.as_ref().filter(|_| drag.is_none());
            let is_draft = draft.is_some_and(|draft| draft.moved.contains(key));
            let tile = |bounds, cx: &mut Context<Self>| {
                let look = Look {
                    bounds,
                    is_selected: key == selected,
                    is_main: main.as_ref() == Some(key),
                    is_draft,
                    name: spoken_name(self.desktop.read(cx), display, &sheet.layout),
                };
                self.tile(display, look, cx)
            };
            if let Some(drag) = drag {
                let start = sheet.drawing.area(key).map(|area| sheet.view.bounds(area));
                targets.push((bounds, cx.theme().primary));
                lifted =
                    start.map(|start| tile(start + drag.way(), cx).opacity(0.9).into_any_element());
            } else {
                tiles.push(tile(bounds, cx).into_any_element());
                if is_draft {
                    let focus = self.tiles.get(key);
                    let has_focus = focus.is_some_and(|focus| focus.is_focused(window));
                    let color = if has_focus {
                        cx.theme().ring
                    } else {
                        cx.theme().primary
                    };
                    targets.push((bounds, color));
                }
            }
        }
        let dimension = sheet
            .drawing
            .area(selected)
            .filter(|_| help.is_none() && self.drag.as_ref().is_none_or(|drag| !drag.is_moving))
            .zip(find(selected).and_then(|display| display.physical_size))
            .map(|(area, size)| (sheet.view.bounds(area), size.width));
        let lower_edge = sheet.view.bounds(sheet.drawing.bounds()).bottom();
        let grid = cx.theme().border.opacity(0.35);
        let accent = cx.theme().primary;
        div()
            .id("arrangement")
            .role(Role::RadioGroup)
            .aria_label("Displays")
            .relative()
            .flex_none()
            .w_full()
            .h(sheet.height)
            .overflow_hidden()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(paint_grid(sheet.view, grid))
            .children(
                dimension.map(|(bounds, width)| dimension_line(bounds, width, lower_edge, cx)),
            )
            .children(tiles)
            .children(targets.into_iter().map(|(bounds, color)| {
                place(bounds)
                    .border_2()
                    .border_dashed()
                    .border_color(color)
                    .bg(accent.opacity(0.1))
            }))
            .children(lifted)
            .children(help.map(|help| help_line(help, cx)))
            .when(self.drag.is_some(), |this| {
                this.cursor_grabbing().child(Self::follow_pointer(cx))
            })
    }

    /// Returns the arrangement that the drawing shows.
    fn layout(&self, cx: &App) -> Layout {
        let draft = self.draft.as_ref();
        draft.map_or_else(
            || self.desktop.read(cx).layout(),
            |draft| draft.layout.clone(),
        )
    }

    /// Returns the explanation of the keys while the user selects a display with
    /// the keyboard.
    fn help(&self, sheet: &Sheet, window: &Window) -> Option<&'static str> {
        let has_other_displays = sheet.drawing.areas().count() > 1;
        let has_focus = window.last_input_was_keyboard()
            && self.drag.is_none()
            && sheet.drawing.areas().any(|(key, _)| {
                let tile = self.tiles.get(key);
                tile.is_some_and(|tile| tile.is_focused(window))
            });
        (has_other_displays && has_focus).then(|| self.keys())
    }

    /// Returns the explanation of the keys that work now.
    const fn keys(&self) -> &'static str {
        if self.draft.is_some() {
            DRAFT_HELP
        } else {
            MOVE_HELP
        }
    }

    /// Creates the picture of a display.
    fn tile(
        &self,
        display: &Display,
        look: Look,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let Look {
            bounds,
            is_selected,
            is_main,
            is_draft,
            name,
        } = look;
        let desktop = self.desktop.read(cx);
        let key = display.key.clone();
        let label = desktop.label(&key).unwrap_or(&display.name).to_owned();
        let number = desktop.number(&key).unwrap_or_default();
        let mode = display.placement.mode;
        let mirrors: Vec<_> = desktop
            .displays()
            .iter()
            .filter(|other| other.placement.mirrors.as_ref() == Some(&key))
            .cloned()
            .collect();
        let has_name = bounds.size.width >= NAMED_WIDTH;
        let letter_size = self.real_size(display, mode.size, cx);
        let (edge, background) = if is_selected {
            (
                cx.theme().primary,
                cx.theme().popover.blend(cx.theme().primary.opacity(0.14)),
            )
        } else {
            (
                cx.theme().muted_foreground.opacity(0.55),
                cx.theme().popover,
            )
        };
        let focus = self.tiles.get(&key);
        let has_other_displays = desktop.displays().len() > 1;
        let (pressed, clicked, typed) = (key.clone(), key.clone(), key);
        let bar = is_main.then(|| self.menu_bar(display, edge, cx));
        place(bounds)
            .id(("display", number))
            .role(Role::RadioButton)
            .aria_label(name)
            .when(has_other_displays, |this| {
                this.aria_description(self.keys())
            })
            .aria_toggled(Toggled::from(is_selected))
            .debug_selector(|| format!("display {number}"))
            .tab_index(0)
            .when_some(focus, |this, focus| this.track_focus(focus))
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(background)
            .border_1()
            .when(!is_draft, |this| {
                let ring = cx.theme().ring;
                this.border_color(edge)
                    .focus_visible(move |style| style.border_color(ring))
            })
            // A second border inside the display would move its content.
            .when(is_selected && !is_draft, |this| {
                this.shadow(vec![gpui_kit::BoxShadow {
                    color: edge,
                    offset: gpui_kit::Point::default(),
                    blur_radius: px(0.),
                    spread_radius: px(1.),
                    inset: false,
                }])
            })
            .when(!has_name, |this| this.tooltip(tooltip(label.clone())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    this.press(&pressed, Part::Display, event.position, cx);
                }),
            )
            .on_click(
                cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| {
                    // Return and Space are clicks too.
                    if event.is_keyboard() && this.draft.is_some() {
                        this.apply_draft(cx);
                    } else {
                        this.select(clicked.clone(), cx);
                    }
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.on_tile_key(event, &typed, window, cx);
            }))
            .child(
                div()
                    .absolute()
                    .top(MENU_BAR_HEIGHT + px(3.))
                    .left(px(6.))
                    .right(px(4.))
                    .flex()
                    .gap_1()
                    .text_size(CAPTION)
                    .line_height(px(14.))
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        div()
                            .flex_none()
                            .text_color(cx.theme().foreground)
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(number.to_string()),
                    )
                    .when(has_name, |this| {
                        this.child(div().min_w_0().truncate().child(label))
                    }),
            )
            .children(letter_size.map(|letter_size| {
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(10.))
                    .h(px(1.))
                    .child(baseline_text(
                        "Aa".into(),
                        letter_size,
                        cx.theme().foreground,
                        gpui_kit::TextAlign::Center,
                    ))
            }))
            .children(bar)
            .when(display.is_builtin, |this| {
                // The base with the notch for the finger shows a MacBook.
                this.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(BASE_HEIGHT)
                        .flex()
                        .justify_center()
                        .bg(edge)
                        .child(div().w(px(14.)).h(px(2.)).rounded_b(px(2.)).bg(background)),
                )
            })
            .children(self.mirror_marks(&mirrors, cx))
    }

    /// Creates the mark of the main display. The user can drag it to another
    /// display.
    fn menu_bar(
        &self,
        display: &Display,
        color: Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let key = display.key.clone();
        div()
            .id("menu-bar")
            .debug_selector(|| "menu bar".to_owned())
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(MENU_BAR_HANDLE)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    this.press(&key, Part::MenuBar, event.position, cx);
                    cx.stop_propagation();
                }),
            )
            .child(div().h(MENU_BAR_HEIGHT).bg(color))
    }

    /// Creates a button for each display that shows the same image. These displays
    /// have no place of their own on the desktop.
    fn mirror_marks(
        &self,
        mirrors: &[Display],
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let desktop = self.desktop.read(cx);
        let layout = desktop.layout();
        let marks: Vec<_> = mirrors
            .iter()
            .map(|display| {
                let key = display.key.clone();
                let label = desktop.label(&key).unwrap_or(&display.name).to_owned();
                let is_selected = self.selected.as_ref() == Some(&key);
                let number = desktop.number(&key).unwrap_or_default();
                let mark = Button::new(("mirror", display.id as usize))
                    .small()
                    .role(Role::RadioButton)
                    .toggled(is_selected)
                    .accessibility_label(spoken_name(desktop, display, &layout))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select(key.clone(), cx);
                        cx.stop_propagation();
                    }))
                    .child(control_text(number.to_string()));
                let mark = if is_selected {
                    mark.primary()
                } else {
                    mark.outline()
                };
                explained(mark, format!("{label} shows the same image"))
            })
            .collect();
        (!marks.is_empty()).then(|| {
            div()
                .absolute()
                .right(px(4.))
                .bottom(px(4.))
                .flex()
                .gap_1()
                // A press on a mark is not the start of a drag of the display.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(marks)
        })
    }

    /// The arrow keys select another display. With the Option key, they move the
    /// display.
    fn on_tile_key(
        &mut self,
        event: &KeyDownEvent,
        key: &DisplayKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The marks of the mirrors are in the display and pass their keys to it.
        let has_focus = self
            .tiles
            .get(key)
            .is_some_and(|tile| tile.is_focused(window));
        if !has_focus || self.drag.is_some() {
            return;
        }
        let side = match event.keystroke.key.as_str() {
            "left" => Side::Left,
            "right" => Side::Right,
            "up" => Side::Above,
            "down" => Side::Below,
            _ => return,
        };
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.platform || modifiers.function {
            return;
        }
        match (modifiers.alt, modifiers.shift) {
            (false, false) => self.select_next(key, side, window, cx),
            (true, false) => self.move_by_step(key, side, STEP, cx),
            (true, true) => self.move_by_step(key, side, SMALL_STEP, cx),
            (false, true) => return,
        }
        cx.stop_propagation();
    }

    /// Selects the display on a side of another display, and gives it the focus.
    fn select_next(
        &mut self,
        key: &DisplayKey,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let displays = self.desktop.read(cx).displays().to_vec();
        let drawing = Drawing::of(&displays, &self.layout(cx));
        let Some(next) = drawing.next(key, side) else {
            return;
        };
        if let Some(tile) = self.tiles.get(next) {
            tile.focus(window, cx);
        }
        self.select(next.clone(), cx);
    }

    /// Moves a display in the drawing. The displays do not change yet.
    fn move_by_step(&mut self, key: &DisplayKey, side: Side, length: u32, cx: &mut Context<Self>) {
        self.select(key.clone(), cx);
        let before = self.desktop.read(cx).layout();
        let mut draft = self.draft.take().unwrap_or_else(|| Draft {
            layout: before.clone(),
            before,
            moved: BTreeSet::new(),
        });
        if draft.layout.step(key, side, length) {
            draft.moved.insert(key.clone());
        }
        self.draft = Some(draft).filter(|draft| draft.layout != draft.before);
    }

    /// Shows the prepared arrangement on the displays.
    fn apply_draft(&mut self, cx: &mut Context<Self>) {
        if let Some(draft) = self.draft.take() {
            self.desktop
                .update(cx, |desktop, cx| desktop.change(draft.layout, cx));
            cx.notify();
        }
    }

    /// Removes the prepared arrangement if the displays changed in the meantime.
    /// It would undo that change.
    pub(super) fn drop_old_draft(&mut self, cx: &App) {
        let layout = self.desktop.read(cx).layout();
        self.draft.take_if(|draft| draft.before != layout);
    }

    fn press(
        &mut self,
        key: &DisplayKey,
        part: Part,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.select(key.clone(), cx);
        if self.desktop.read(cx).displays().len() > 1 {
            self.drag = Some(Drag {
                key: key.clone(),
                part,
                start: position,
                position,
                is_moving: false,
            });
        }
    }

    /// Creates an element that follows the pointer until the end of the drag. The
    /// pointer can leave the drawing and the window.
    fn follow_pointer(cx: &Context<Self>) -> impl IntoElement + use<> {
        let panel = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let moved = panel.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        // The panel exists while its window gets events.
                        let _ = moved.update(cx, |this, cx| this.drag_to(event.position, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        let _ = panel.update(cx, |this, cx| this.drop_at(event.position, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn drag_to(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(drag) = &mut self.drag {
            drag.position = position;
            drag.is_moving |= drag.way().magnitude() >= DRAG_DISTANCE;
            cx.notify();
        }
    }

    /// Ends the drag, and shows the new arrangement on the displays.
    fn drop_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag_to(position, cx);
        let Some(drag) = self.drag.take().filter(|drag| drag.is_moving) else {
            return;
        };
        let displays = self.desktop.read(cx).displays().to_vec();
        let sheet = Sheet::new(&displays, self.layout(cx));
        let layout = match drag.part {
            Part::Display => sheet.moved(&drag).map(|end| end.layout),
            Part::MenuBar => sheet.drop_target(position).map(|key| {
                let mut layout = sheet.layout.clone();
                layout.set_main(key);
                layout
            }),
        };
        if let Some(layout) = layout {
            self.draft = None;
            self.desktop
                .update(cx, |desktop, cx| desktop.change(layout, cx));
        }
    }
}

/// Returns the name of a display for screen readers. The name contains the
/// position, because the reader does not describe the drawing.
fn spoken_name(desktop: &Desktop, display: &Display, layout: &Layout) -> String {
    let number = |key| desktop.number(key).unwrap_or_default();
    let key = &display.key;
    let label = desktop.label(key).unwrap_or(&display.name);
    let mut name = format!("Display {}, {label}", number(key));
    if let Some(source) = &display.placement.mirrors {
        name += &format!(", shows the image of display {}", number(source));
        return name;
    }
    if layout.main() == Some(key) {
        name += ", main display";
    } else if let Some((side, other)) = neighbor(layout, key) {
        let side = match side {
            Side::Left => "left of",
            Side::Right => "right of",
            Side::Above => "above",
            Side::Below => "below",
        };
        name += &format!(", {side} display {}", number(other));
    }
    name + &format!(", {}", display.placement.mode.size)
}

/// Creates an element at a position in the drawing.
fn place(bounds: Bounds<Pixels>) -> gpui_kit::Div {
    div()
        .absolute()
        .left(bounds.left() + GAP / 2.)
        .top(bounds.top() + GAP / 2.)
        .w(bounds.size.width - GAP)
        .h(bounds.size.height - GAP)
        .rounded(px(4.))
}

/// Creates the explanation of the keys below the displays.
fn help_line(text: &'static str, cx: &App) -> impl IntoElement + use<> {
    div()
        .debug_selector(|| "keyboard help".to_owned())
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(6.))
        .text_center()
        .text_size(CAPTION)
        .line_height(px(14.))
        .text_color(cx.theme().muted_foreground)
        .child(text!(text))
}

/// Draws the grid. Its lines go through the corner of the main display.
fn paint_grid(view: View, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window: &mut Window, _: &mut App| {
            let step = GRID * view.scale;
            let lines = |start: f64, length: Pixels| {
                let first = start.rem_euclid(step);
                (0..)
                    .map(move |index| px((first + f64::from(index) * step) as f32))
                    .take_while(move |position| *position < length)
            };
            for x in lines(view.origin.0, bounds.size.width) {
                let origin = point(bounds.left() + x, bounds.top());
                let line = Bounds::new(origin, size(px(1.), bounds.size.height));
                window.paint_quad(fill(line, color));
            }
            for y in lines(view.origin.1, bounds.size.height) {
                let origin = point(bounds.left(), bounds.top() + y);
                let line = Bounds::new(origin, size(bounds.size.width, px(1.)));
                window.paint_quad(fill(line, color));
            }
        },
    )
    .absolute()
    .inset_0()
}

/// Draws the width of a display below all displays, as in a technical drawing.
fn dimension_line(
    bounds: Bounds<Pixels>,
    millimeters: f64,
    lower_edge: Pixels,
    cx: &App,
) -> impl IntoElement + use<> {
    const TICK: Pixels = px(7.);
    let color = cx.theme().muted_foreground;
    let tick = || div().flex_none().w(px(1.)).h(TICK).bg(color);
    let line = || div().flex_1().h(px(1.)).bg(color);
    div()
        .absolute()
        .left(bounds.left() + GAP / 2.)
        .w(bounds.size.width - GAP)
        .top(lower_edge + px(8.))
        .h(px(14.))
        .flex()
        .items_center()
        .child(tick())
        .child(line())
        .child(
            div()
                .flex_none()
                .px_1()
                .text_size(CAPTION)
                .line_height(px(14.))
                .text_color(cx.theme().muted_foreground)
                .child(text!(format!("{millimeters:.0} mm"))),
        )
        .child(line())
        .child(tick())
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::{
        fixtures::{self, BUILT_IN, FakeMac, LEFT, key},
        settings::Settings,
    };

    #[gpui_kit::test]
    fn a_screen_reader_describes_the_position(cx: &mut TestAppContext) {
        let mac = FakeMac::new(fixtures::displays());
        let (desktop, _readings) = cx.update(|cx| {
            cx.set_global(Settings::default());
            mac.desktop(cx)
        });
        let names = |layout: &Layout, cx: &TestAppContext| {
            desktop.read_with(cx, |desktop, _| {
                let displays = desktop.displays().iter();
                displays
                    .map(|display| spoken_name(desktop, display, layout))
                    .collect::<Vec<_>>()
            })
        };
        let mut layout = Layout::of(&fixtures::displays());
        assert_eq!(
            names(&layout, cx),
            [
                "Display 1, Aoba 27U (left), main display, 1920 × 1080",
                "Display 2, Aoba 27U (right), right of display 1, 1920 × 1080",
                "Display 3, Built-in Liquid Retina XDR Display, right of display 2, 1512 × 982",
            ]
        );
        // The name follows a move that the user has not applied yet.
        layout.move_to(&key(BUILT_IN), narabe_core::Point { x: 200, y: 1_080 });
        assert_eq!(
            names(&layout, cx)[2],
            "Display 3, Built-in Liquid Retina XDR Display, below display 1, 1512 × 982"
        );

        desktop.update(cx, |desktop, cx| {
            desktop.set_mirror(&key(BUILT_IN), Some(&key(LEFT)), cx);
        });
        let layout = desktop.read_with(cx, |desktop, _| desktop.layout());
        assert!(names(&layout, cx)[2].ends_with(", shows the image of display 1"));
    }
}
