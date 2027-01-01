//! Tests of the windows with simulated input and synthetic displays.

use std::rc::Rc;

use futures_channel::mpsc::UnboundedSender;
use gpui_kit::{
    Action, AnyWindowHandle, App, Bounds, Context, Entity, KeyDownEvent, KeyUpEvent, Keystroke,
    Modifiers, MouseButton, Pixels, Point, Render, Size, TestAppContext, VisualTestContext, Window,
    base::Root,
    component::input,
    point,
    prelude::*,
    px,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use narabe_core::{
    Display, DisplayBrightness, DisplayKey, Layout, LengthUnit, RefreshRate, SizeRange, TRIAL_TIME,
};
use narabe_macos::{Error, ItemPosition, KeyPress, Lifetime, LoginItemStatus};

use crate::{
    actions,
    brightness::{Command, LastChange, Reading},
    desktop::{Desktop, Notice},
    fixtures::{self, BUILT_IN, FakeMac, LEFT, RIGHT, key},
    login_item::fake::FakeLoginItem,
    settings::{self, Settings, ShortcutTarget},
    theme,
    ui::{
        confirmation::{self, Confirmation},
        panel::{self, Panel},
        preferences::{self, LOGIN_ITEM_NAME, Page, Preferences},
    },
};

mod voiceover;

/// The name of a size in the list, with the remark next to it.
const SMALL_SIZE: &str = "1024 × 768, Low resolution";

/// The app on a fake Mac.
struct Fixture {
    mac: FakeMac,
    desktop: Entity<Desktop>,
    _readings: UnboundedSender<Vec<Reading>>,
}

impl Fixture {
    fn new(displays: Vec<Display>, settings: Settings, cx: &mut TestAppContext) -> Self {
        let mac = FakeMac::new(displays);
        let (desktop, readings) = cx.update(|cx: &mut App| {
            gpui_kit::init(cx);
            theme::init(cx);
            cx.set_global(settings);
            actions::init(cx);
            mac.desktop(cx)
        });
        readings.unbounded_send(fixtures::readings()).unwrap();
        cx.run_until_parked();
        mac.commands();
        Self {
            mac,
            desktop,
            _readings: readings,
        }
    }

    fn requests(&self) -> Vec<(Layout, Lifetime)> {
        std::mem::take(&mut self.mac.state.borrow_mut().requests)
    }

    /// Returns the arrangement of the only request since the last call. The user
    /// has not confirmed it.
    fn trial(&self) -> Layout {
        let mut requests = self.requests();
        assert_eq!(requests.len(), 1);
        let (layout, lifetime) = requests.remove(0);
        assert_eq!(lifetime, Lifetime::UntilQuit);
        layout
    }

    fn brightness_changes(&self) -> Vec<DisplayBrightness> {
        let commands = self.mac.commands().into_iter();
        commands
            .filter_map(|command| match command {
                Command::Change(change) => Some(change),
                _ => None,
            })
            .collect()
    }
}

/// Opens a window with a view, as the app does.
fn open<V: Render + 'static>(
    size: Size<Pixels>,
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) -> (Entity<V>, &mut VisualTestContext) {
    let mut view = None;
    let window = cx.open_window(size, |window, cx| {
        let content = cx.new(|cx| build(window, cx));
        view = Some(content.clone());
        Root::new(content, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.run_until_parked();
    (view.expect("the window exists"), cx)
}

/// Opens the panel with the displays of the fixtures.
fn open_panel(cx: &mut TestAppContext) -> (Fixture, Entity<Panel>, &mut VisualTestContext) {
    let fixture = Fixture::new(fixtures::displays(), fixtures::settings(), cx);
    let (panel, cx) = open(panel::SIZE, cx, Panel::new);
    fixture.mac.commands();
    (fixture, panel, cx)
}

/// Returns the place of the control with this name for VoiceOver, or of the part
/// of a drawing with this name for tests. A control that is the last one is in
/// front of the others.
fn control(name: &'static str, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    let bounds = cx.update(|window, cx| {
        window.render_frame(cx);
        let control = window.find_all_by_label(name).pop()?;
        Some(control.bounds())
    });
    bounds.or_else(|| cx.debug_bounds(name))
}

/// Returns the middle of a control.
fn at(name: &'static str, cx: &mut VisualTestContext) -> Point<Pixels> {
    control(name, cx)
        .unwrap_or_else(|| panic!("no control has the name {name}"))
        .center()
}

fn click(name: &'static str, cx: &mut VisualTestContext) {
    let position = at(name, cx);
    cx.simulate_click(position, Modifiers::default());
}

/// Presses and releases a key, which clicks the control with the focus.
fn press(key: &'static str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(key);
    let keystroke = Keystroke::parse(key).unwrap();
    cx.simulate_event(KeyUpEvent { keystroke });
}

/// Repeats a key that is already down, and releases the key.
fn hold_and_release(key: &'static str, cx: &mut VisualTestContext) {
    let keystroke = Keystroke::parse(key).unwrap();
    for _ in 0..3 {
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: true,
            prefer_character_input: false,
        });
    }
    cx.simulate_event(KeyUpEvent { keystroke });
}

fn press_and_move(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
    let modifiers = Modifiers::default();
    cx.simulate_mouse_move(from, None, modifiers);
    cx.simulate_mouse_down(from, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(to, MouseButton::Left, modifiers);
}

fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
    press_and_move(from, to, cx);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
}

fn width(layout: &Layout, name: &str) -> u32 {
    layout.placement(&key(name)).unwrap().mode.size.width
}

fn origin(layout: &Layout, name: &str) -> (i32, i32) {
    let origin = layout.placement(&key(name)).unwrap().origin;
    (origin.x, origin.y)
}

#[gpui_kit::test]
fn a_click_on_a_letter_changes_the_size(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    click("step 1600", cx);
    assert_eq!(width(&fixture.trial(), LEFT), 1_600);

    // The panel shows the settings of the display that the user selected.
    click("display 3", cx);
    assert_eq!(fixture.requests(), []);
    click("step 1800", cx);
    assert_eq!(width(&fixture.trial(), BUILT_IN), 1_800);
}

#[gpui_kit::test]
fn the_arrow_keys_show_a_size_before_the_change(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    // The keys pass the three displays and the two lists.
    cx.simulate_keystrokes("tab tab tab tab tab tab left left right");
    assert_eq!(fixture.requests(), []);
    cx.simulate_keystrokes("enter");
    assert_eq!(width(&fixture.trial(), LEFT), 1_600);
}

#[gpui_kit::test]
fn escape_cancels_the_preview(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    cx.simulate_keystrokes("tab tab tab tab tab tab left escape");
    cx.simulate_keystrokes("tab tab tab tab tab tab enter");
    assert_eq!(fixture.requests(), []);
}

#[gpui_kit::test]
fn the_list_contains_each_size_and_refresh_rate(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    click("1920 × 1080", cx);
    click(SMALL_SIZE, cx);
    assert_eq!(width(&fixture.trial(), LEFT), 1_024);

    click("60 Hz", cx);
    click("30 Hz", cx);
    let layout = fixture.trial();
    let mode = layout.placement(&key(LEFT)).unwrap().mode;
    assert_eq!(
        (mode.size.width, mode.refresh_rate),
        (1_024, RefreshRate(30_000))
    );
}

#[gpui_kit::test]
fn a_click_beside_a_list_only_closes_it(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    click("1920 × 1080", cx);
    assert!(control(SMALL_SIZE, cx).is_some());
    click("step 1280", cx);
    assert!(control(SMALL_SIZE, cx).is_none());
    assert_eq!(fixture.requests(), []);

    // The click has no effect after the list closed, and the next click works.
    click("step 1280", cx);
    assert_eq!(width(&fixture.trial(), LEFT), 1_280);
}

#[gpui_kit::test]
fn the_keys_select_a_size_in_the_list(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    // The keys pass the three displays.
    cx.simulate_keystrokes("tab tab tab tab");
    press("enter", cx);
    assert!(control(SMALL_SIZE, cx).is_some());
    // The list starts at the current size. The Tab key moves in the list.
    cx.simulate_keystrokes("down shift-tab tab enter");
    let sizes = fixture.desktop.read_with(cx, |desktop, _| {
        desktop.display(&key(LEFT)).unwrap().sizes(SizeRange::All)
    });
    let current = sizes.iter().position(|size| size.width == 1_920).unwrap();
    assert_eq!(width(&fixture.trial(), LEFT), sizes[current + 1].width);
    assert!(control(SMALL_SIZE, cx).is_none());
}

#[gpui_kit::test]
fn a_held_key_changes_the_size_only_once(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    // The keys pass the three displays.
    cx.simulate_keystrokes("tab tab tab tab");
    press("enter", cx);
    cx.simulate_keystrokes("down enter");
    // The repetitions open the list again, and select the size that is now current.
    hold_and_release("enter", cx);
    fixture.trial();
}

#[gpui_kit::test]
fn a_held_key_repeats_in_a_text_field(cx: &mut TestAppContext) {
    let (_, _, cx) = open_preferences(Page::Desks, cx);
    cx.simulate_keystrokes("tab tab cmd-a");
    cx.simulate_input("A");
    let is_prevented = cx.update(|window, cx| {
        let event = KeyDownEvent {
            keystroke: Keystroke::parse("space").unwrap(),
            is_held: true,
            prefer_character_input: false,
        };
        window
            .dispatch_event(gpui_kit::PlatformInput::KeyDown(event), cx)
            .default_prevented
    });
    assert!(!is_prevented);
}

#[gpui_kit::test]
fn escape_closes_a_list_before_the_other_activities(cx: &mut TestAppContext) {
    let (_, panel, cx) = open_panel(cx);
    click("Save as desk…", cx);
    for close in ["escape", "cmd-w", "tab escape"] {
        click("1920 × 1080", cx);
        assert!(control(SMALL_SIZE, cx).is_some());
        cx.simulate_keystrokes(close);
        assert!(control(SMALL_SIZE, cx).is_none(), "{close}");
        assert!(control("Name of the desk", cx).is_some(), "{close}");
    }
    cx.simulate_keystrokes("escape");
    assert!(control("Name of the desk", cx).is_none());
    drop(panel);
}

#[gpui_kit::test]
fn a_list_disappears_with_its_display(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    click("60 Hz", cx);
    assert!(control("30 Hz", cx).is_some());
    fixture.mac.state.borrow_mut().displays = vec![fixtures::built_in()];
    fixture.desktop.update(cx, Desktop::refresh);
    cx.run_until_parked();
    assert!(control("30 Hz", cx).is_none());
    // The panel still gets the keys and the clicks.
    click("Save as desk…", cx);
    assert!(control("Name of the desk", cx).is_some());
}

#[gpui_kit::test]
fn a_drag_moves_a_display(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    let (from, to) = (at("display 3", cx), at("display 1", cx));
    drag(from, point(px(2.), to.y), cx);
    let layout = fixture.trial();
    let (x, _) = origin(&layout, BUILT_IN);
    assert_eq!(x, -1_512);
    assert_eq!(origin(&layout, LEFT), (0, 0));
    assert_eq!(origin(&layout, RIGHT), (1_920, 0));
}

#[gpui_kit::test]
fn a_small_movement_is_a_click(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    let from = at("display 3", cx);
    drag(from, from + point(px(2.), px(-2.)), cx);
    assert_eq!(fixture.requests(), []);
    assert!(control("Make main", cx).is_some());
}

#[gpui_kit::test]
fn escape_cancels_a_drag(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    let (from, to) = (at("display 3", cx), at("display 1", cx));
    press_and_move(from, to, cx);
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    assert_eq!(fixture.requests(), []);
}

#[gpui_kit::test]
fn the_arrow_keys_select_a_display(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    let is_selected = |step, cx: &mut VisualTestContext| control(step, cx).is_some();
    // Only the MacBook has the size with 1800 points.
    cx.simulate_keystrokes("tab right right");
    assert!(is_selected("step 1800", cx));
    // No display is on this side.
    cx.simulate_keystrokes("right up");
    assert!(is_selected("step 1800", cx));
    cx.simulate_keystrokes("left");
    assert!(!is_selected("step 1800", cx));
    assert_eq!(fixture.requests(), []);
}

#[gpui_kit::test]
fn the_keyboard_moves_a_display(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    cx.simulate_keystrokes("tab tab tab alt-down alt-down alt-shift-up");
    assert_eq!(
        fixture.requests(),
        [],
        "the user has not confirmed the move"
    );
    press("enter", cx);
    let layout = fixture.trial();
    assert_eq!(origin(&layout, BUILT_IN), (3_840, 137));
    assert_eq!(origin(&layout, RIGHT), (1_920, 0));

    // The move is complete, so Return only selects the display.
    press("enter", cx);
    assert_eq!(fixture.requests(), []);

    // Other modifiers belong to macOS and to VoiceOver.
    cx.simulate_keystrokes("ctrl-alt-down cmd-alt-down ctrl-down shift-down");
    press("enter", cx);
    assert_eq!(fixture.requests(), []);
}

#[gpui_kit::test]
fn escape_cancels_a_move_with_the_keyboard(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    cx.simulate_keystrokes("tab tab tab alt-left escape");
    press("enter", cx);
    assert_eq!(fixture.requests(), []);
    // The focus stays on the display.
    cx.simulate_keystrokes("alt-left");
    press("enter", cx);
    assert_eq!(origin(&fixture.trial(), BUILT_IN), (3_820, 1_080));
}

#[gpui_kit::test]
fn the_pointer_continues_a_move_with_the_keyboard(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    cx.simulate_keystrokes("tab tab tab alt-down");
    let (from, to) = (at("menu bar", cx), at("display 2", cx));
    drag(from, to, cx);
    let layout = fixture.trial();
    assert_eq!(layout.main(), Some(&key(RIGHT)));
    assert_eq!(origin(&layout, BUILT_IN), (1_920, 118));
}

#[gpui_kit::test]
fn another_change_ends_a_move_with_the_keyboard(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    cx.simulate_keystrokes("tab tab tab alt-down");
    fixture
        .desktop
        .update(cx, |desktop, cx| desktop.set_main(&key(RIGHT), cx));
    cx.run_until_parked();
    fixture.trial();
    press("enter", cx);
    assert_eq!(fixture.requests(), []);
}

#[gpui_kit::test]
fn the_panel_explains_the_keys_of_a_display(cx: &mut TestAppContext) {
    let (_, _, cx) = open_panel(cx);
    let has_help = |cx: &mut VisualTestContext| control("keyboard help", cx).is_some();
    assert!(!has_help(cx));
    click("display 2", cx);
    assert!(!has_help(cx), "the user works with the pointer");
    cx.simulate_keystrokes("right");
    assert!(has_help(cx));
    cx.simulate_keystrokes("tab");
    assert!(!has_help(cx), "another control has the focus");
}

#[gpui_kit::test]
fn the_menu_bar_moves_to_another_display(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    let (from, to) = (at("menu bar", cx), at("display 2", cx));
    drag(from, to, cx);
    assert_eq!(fixture.trial().main(), Some(&key(RIGHT)));

    // A place without a display changes nothing.
    let from = at("menu bar", cx);
    drag(from, point(px(4.), px(4.)), cx);
    assert_eq!(fixture.requests(), []);

    click("display 3", cx);
    click("Make main", cx);
    assert_eq!(fixture.trial().main(), Some(&key(BUILT_IN)));
}

#[gpui_kit::test]
fn the_texts_match_after_one_click(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    click("Match text sizes", cx);
    let layout = fixture.trial();
    assert_eq!(width(&layout, LEFT), 1_920);
    // The built-in display has its largest text, which is still smaller.
    assert_eq!(width(&layout, BUILT_IN), 1_024);
    click("Match text sizes", cx);
    assert_eq!(fixture.requests(), [], "the button is disabled");
}

#[gpui_kit::test]
fn the_button_explains_why_the_texts_cannot_match(cx: &mut TestAppContext) {
    let fixture = Fixture::new(fixtures::displays(), Settings::default(), cx);
    // Only the displays in `unknown` do not report their size.
    let hint = |unknown: &[&str], cx: &mut TestAppContext| {
        for (display, original) in fixture
            .mac
            .state
            .borrow_mut()
            .displays
            .iter_mut()
            .zip(fixtures::displays())
        {
            let is_known = !unknown.contains(&display.key.0.as_str());
            display.physical_size = original.physical_size.filter(|_| is_known);
        }
        fixture.desktop.update(cx, Desktop::refresh);
        fixture.desktop.read_with(cx, |desktop, _| {
            let display = desktop.display(&key(LEFT)).unwrap();
            panel::matching_hint(desktop, display, "Left")
        })
    };
    assert_eq!(
        hint(&[], cx),
        "Makes texts on the other displays as large as on Left"
    );
    assert_eq!(
        hint(&[LEFT], cx),
        "Left does not report its physical size. Click Enter size"
    );
    assert_eq!(
        hint(&[RIGHT, BUILT_IN], cx),
        "The other displays do not report their physical size. Select one, and click Enter size"
    );
    // The other external display already has the closest size.
    assert_eq!(
        hint(&[BUILT_IN], cx),
        "The other displays already have the closest size"
    );
}

/// Opens the panel while the left display does not report its size.
fn open_panel_with_projector(
    cx: &mut TestAppContext,
) -> (Fixture, Entity<Panel>, &mut VisualTestContext) {
    let mut displays = fixtures::displays();
    displays[0].physical_size = None;
    let fixture = Fixture::new(displays, fixtures::settings(), cx);
    let (panel, cx) = open(panel::SIZE, cx, Panel::new);
    (fixture, panel, cx)
}

fn diagonal(fixture: &Fixture, name: &str, cx: &VisualTestContext) -> Option<String> {
    fixture.desktop.read_with(cx, |desktop, _| {
        let diagonal = desktop.display(&key(name)).unwrap().diagonal()?;
        Some(LengthUnit::Inches.number(diagonal))
    })
}

#[gpui_kit::test]
fn the_user_enters_the_size_of_a_projector(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel_with_projector(cx);
    click("Match text sizes", cx);
    assert_eq!(fixture.requests(), [], "the button is disabled");
    click("Enter size…", cx);
    // Values that no display has stay in the field.
    for text in ["0", "900"] {
        cx.simulate_keystrokes("cmd-a");
        cx.simulate_input(text);
        assert!(control("size problem", cx).is_some(), "{text}");
        cx.simulate_keystrokes("enter");
        assert_eq!(diagonal(&fixture, LEFT, cx), None, "{text}");
    }
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("27");
    assert!(control("size problem", cx).is_none());
    assert!(control("Reset", cx).is_none(), "nothing to reset");
    cx.simulate_keystrokes("enter");
    assert_eq!(diagonal(&fixture, LEFT, cx).as_deref(), Some("27.0"));
    click("Match text sizes", cx);
    assert_eq!(width(&fixture.trial(), BUILT_IN), 1_024);

    // The value survives another report of macOS.
    fixture.desktop.update(cx, Desktop::refresh);
    assert_eq!(diagonal(&fixture, LEFT, cx).as_deref(), Some("27.0"));
}

#[gpui_kit::test]
fn an_entered_size_replaces_the_reported_one(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    assert_eq!(diagonal(&fixture, LEFT, cx).as_deref(), Some("27.1"));
    click("Diagonal 27.1 in", cx);
    // The field contains the current value, and typing replaces it.
    cx.simulate_input("32");
    click("Save", cx);
    assert_eq!(diagonal(&fixture, LEFT, cx).as_deref(), Some("32.0"));
    assert_eq!(diagonal(&fixture, RIGHT, cx).as_deref(), Some("27.1"));

    click("Diagonal 32.0 in", cx);
    cx.simulate_keystrokes("escape");
    assert!(control("Diagonal 32.0 in", cx).is_some());
    click("Diagonal 32.0 in", cx);
    click("Reset", cx);
    assert_eq!(diagonal(&fixture, LEFT, cx).as_deref(), Some("27.1"));
    assert!(settings(cx).diagonals.is_empty());
}

#[gpui_kit::test]
fn the_field_for_the_size_belongs_to_one_display(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    click("Diagonal 27.1 in", cx);
    click("display 2", cx);
    assert!(control("Save", cx).is_none());
    // The unit follows the region of the user.
    fixture.mac.state.borrow_mut().length_unit = LengthUnit::Centimeters;
    click("Diagonal 68.8 cm", cx);
    cx.simulate_input("80");
    // The display disconnects while the user types.
    let mut displays = fixtures::displays();
    displays.remove(1);
    fixture.mac.state.borrow_mut().displays = displays;
    fixture.desktop.update(cx, Desktop::refresh);
    cx.run_until_parked();
    assert!(control("Save", cx).is_none());
    assert!(settings(cx).diagonals.is_empty());
}

#[gpui_kit::test]
fn two_displays_of_the_same_model_change_places(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    click("Swap", cx);
    let layout = fixture.trial();
    assert_eq!(origin(&layout, RIGHT), (0, 0));
    assert_eq!(origin(&layout, LEFT), (1_920, 0));
    assert_eq!(origin(&layout, BUILT_IN), (3_840, 98));
}

#[gpui_kit::test]
fn a_display_shows_the_image_of_another_one(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    click("display 3", cx);
    click("Mirror", cx);
    click("Aoba 27U (left)", cx);
    let mirrors = |layout: &Layout| layout.placement(&key(BUILT_IN)).unwrap().mirrors.clone();
    assert_eq!(mirrors(&fixture.trial()), Some(key(LEFT)));
    // The size belongs to the other display.
    assert!(control("Text size", cx).is_none());
    click("Stop mirroring", cx);
    assert_eq!(mirrors(&fixture.trial()), None);
}

#[gpui_kit::test]
fn a_mirror_keeps_its_name(cx: &mut TestAppContext) {
    let fixture = Fixture::new(fixtures::displays(), Settings::default(), cx);
    let refresh_without_names = |cx: &mut TestAppContext, change: fn(&mut DisplayKey)| {
        for display in &mut fixture.mac.state.borrow_mut().displays {
            // macOS reports no name for a display that mirrors another one.
            display.name.clear();
            change(&mut display.key);
            display.placement.key = display.key.clone();
        }
        fixture.desktop.update(cx, Desktop::refresh);
        fixture.desktop.read_with(cx, |desktop, _| {
            let labels = desktop.labeled_displays();
            labels
                .map(|(_, label)| label.to_owned())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        refresh_without_names(cx, |_| ()),
        [
            "Aoba 27U (left)",
            "Aoba 27U (right)",
            "Built-in Liquid Retina XDR Display"
        ]
    );
    // The settings contain the names, so they survive the end of the app.
    let settings = cx.update(|cx| cx.global::<Settings>().clone());
    assert_eq!(settings.model_names[&key(LEFT)], "Aoba 27U");

    // The app sees these displays for the first time.
    assert_eq!(
        refresh_without_names(cx, |key| key.0.push_str(" 2")),
        [
            "External display (left)",
            "External display (right)",
            "Built-in display"
        ]
    );
}

#[gpui_kit::test]
fn a_single_display_has_no_commands_for_several_displays(cx: &mut TestAppContext) {
    let fixture = Fixture::new(vec![fixtures::built_in()], Settings::default(), cx);
    let (_, cx) = open(panel::SIZE, cx, Panel::new);
    for name in ["Match text sizes", "Swap", "Mirror", "Make main"] {
        assert!(control(name, cx).is_none(), "{name}");
    }
    let from = at("display 1", cx);
    drag(from, from + point(px(60.), px(0.)), cx);
    cx.simulate_keystrokes("alt-right");
    press("enter", cx);
    assert_eq!(fixture.requests(), []);
    assert!(control("keyboard help", cx).is_none());
}

#[gpui_kit::test]
fn the_panel_works_without_a_display(cx: &mut TestAppContext) {
    let fixture = Fixture::new(Vec::new(), Settings::default(), cx);
    let (_, cx) = open(panel::SIZE, cx, Panel::new);
    assert!(control("Settings", cx).is_some());
    let mut display = fixtures::built_in();
    display.physical_size = None;
    fixture.mac.state.borrow_mut().displays = vec![display];
    fixture.desktop.update(cx, Desktop::refresh);
    cx.run_until_parked();
    click("step 1352", cx);
    assert_eq!(width(&fixture.trial(), BUILT_IN), 1_352);
}

#[gpui_kit::test]
fn the_slider_changes_the_brightness(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    let change = |level| DisplayBrightness {
        key: key(LEFT),
        level,
    };
    let middle = at("Brightness", cx);
    cx.simulate_click(middle, Modifiers::default());
    assert_eq!(fixture.brightness_changes(), [change(0.5)]);

    // The pointer can leave the slider.
    let outside = point(px(379.), px(5.));
    press_and_move(middle, middle + point(px(20.), px(0.)), cx);
    cx.simulate_mouse_move(outside, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::default());
    assert_eq!(fixture.brightness_changes().last(), Some(&change(1.)));
    cx.simulate_mouse_move(middle, None, Modifiers::default());
    assert_eq!(fixture.brightness_changes(), []);
}

#[gpui_kit::test]
fn the_slider_follows_the_brightness_of_the_display(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    let value = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find_by_label("Brightness").numeric_value()
        })
    };
    let mut readings = fixtures::readings();
    readings[0].level = Some(0.25);
    fixture._readings.unbounded_send(readings.clone()).unwrap();
    assert_eq!(value(cx), Some(25.));
    // Another app changed the brightness.
    readings[0].level = Some(0.75);
    fixture._readings.unbounded_send(readings).unwrap();
    assert_eq!(value(cx), Some(75.));
    assert_eq!(fixture.brightness_changes(), []);

    // The slider shows the brightness of the display that the user selects.
    let level = fixture.desktop.read_with(cx, |desktop, _| {
        desktop.brightness(&key(BUILT_IN)).unwrap().level.unwrap()
    });
    click("display 3", cx);
    let shown = value(cx).unwrap();
    assert!(
        (shown - f64::from(level) * 100.).abs() < 0.01,
        "{shown} {level}"
    );
    assert_eq!(fixture.brightness_changes(), []);
}

#[gpui_kit::test]
fn the_pointer_selects_a_brightness_between_the_steps(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    let middle = at("Brightness", cx);
    cx.simulate_click(middle + point(px(5.), px(0.)), Modifiers::default());
    let changes = fixture.brightness_changes();
    let level = changes[0].level;
    assert!(level > 0.5 && level < 0.5625, "{level}");
}

#[gpui_kit::test]
fn the_keyboard_changes_the_brightness(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    // The button for the size of the display is in front of the slider.
    cx.simulate_keystrokes("tab tab tab tab tab tab tab tab home right");
    let levels: Vec<_> = fixture
        .brightness_changes()
        .into_iter()
        .map(|change| change.level)
        .collect();
    assert_eq!(levels, [0., 0.0625]);
}

#[gpui_kit::test]
fn a_step_continues_from_the_last_request(cx: &mut TestAppContext) {
    let fixture = Fixture::new(fixtures::displays(), Settings::default(), cx);
    // A shortcut selects the display with the pointer, which a test cannot move.
    let step = |step, cx: &mut TestAppContext| {
        fixture.desktop.update(cx, |desktop, cx| {
            desktop.step_brightness(&key(LEFT), step, cx);
        });
        let changes = fixture.brightness_changes();
        changes.last().map(|change| change.level)
    };
    let read = |level, changes, cx: &mut TestAppContext| {
        let mut readings = fixtures::readings();
        readings[0].level = Some(level);
        readings[0].changes = changes;
        fixture._readings.unbounded_send(readings).unwrap();
        cx.run_until_parked();
        fixture.desktop.read_with(cx, |desktop, _| {
            desktop.brightness(&key(LEFT)).unwrap().level
        })
    };
    read(0.5, 0, cx);
    assert_eq!(step(0.125, cx), Some(0.625));
    assert_eq!(step(0.125, cx), Some(0.75));
    // The thread read this value before it received the second change.
    assert_eq!(read(0.625, 1, cx), Some(0.75));
    assert_eq!(step(0.125, cx), Some(0.875));
    // This value is newer. The user changed the brightness with the keyboard.
    assert_eq!(read(0.25, 3, cx), Some(0.25));
    assert_eq!(step(0.125, cx), Some(0.375));
}

#[gpui_kit::test]
fn an_address_changes_the_brightness_before_the_first_reading(cx: &mut TestAppContext) {
    let fixture = Fixture::new(fixtures::displays(), Settings::default(), cx);
    // The app started because of the address, so the thread has not answered yet.
    fixture._readings.unbounded_send(Vec::new()).unwrap();
    cx.run_until_parked();
    let request = narabe_core::Request::from_url("narabe://brightness?level=40").unwrap();
    let result = fixture
        .desktop
        .update(cx, |desktop, cx| desktop.handle_request(request, cx));
    assert_eq!(result, Ok(()));
    let changes = [LEFT, RIGHT, BUILT_IN].map(|name| DisplayBrightness {
        key: key(name),
        level: 0.4,
    });
    assert_eq!(fixture.brightness_changes(), changes);
}

#[gpui_kit::test]
fn a_display_that_does_not_answer_has_no_slider(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    let mut readings = fixtures::readings();
    readings[0].level = None;
    fixture._readings.unbounded_send(readings).unwrap();
    cx.run_until_parked();
    click("Brightness", cx);
    assert_eq!(fixture.brightness_changes(), []);
}

#[gpui_kit::test]
fn the_panel_shows_a_change_without_an_effect(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    let has_note = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        control("brightness note", cx).is_some()
    };
    let read = |changes| {
        let mut readings = fixtures::readings();
        readings[0].last_change = LastChange::Ignored;
        readings[0].changes = changes;
        fixture._readings.unbounded_send(readings).unwrap();
    };
    assert!(!has_note(cx));
    click("Brightness", cx);
    read(1);
    assert!(has_note(cx));
    // The next change is a new attempt.
    click("Brightness", cx);
    assert!(!has_note(cx));
    // The thread checked the earlier change.
    read(1);
    assert!(!has_note(cx));
}

#[gpui_kit::test]
fn the_panel_saves_and_applies_a_desk(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    click("Reading", cx);
    let [(layout, lifetime)] = &fixture.requests()[..] else {
        panic!("the desk is one request");
    };
    assert_eq!(width(layout, LEFT), 1_600);
    assert_eq!(
        *lifetime,
        Lifetime::Permanent,
        "the user confirmed the desk"
    );

    click("Save as desk…", cx);
    // Another desk has this name.
    cx.simulate_input("studio");
    cx.simulate_keystrokes("enter");
    let names = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let desks = cx.global::<Settings>().desks.iter();
            desks.map(|desk| desk.name.clone()).collect::<Vec<_>>()
        })
    };
    assert_eq!(names(cx), ["Studio", "Reading"]);
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("Evening");
    cx.simulate_keystrokes("enter");
    assert_eq!(names(cx), ["Studio", "Reading", "Evening"]);
    assert!(control("Save as desk…", cx).is_some());
    cx.update(|_, cx| {
        let desk = cx.global::<Settings>().desks.last().cloned().unwrap();
        assert_eq!(width(&desk.layout, LEFT), 1_600);
        assert_eq!(desk.brightness.len(), 3);
        assert!(fixture.desktop.read(cx).is_current(&desk));
    });

    // The Edit menu also changes the name.
    click("Save as desk…", cx);
    cx.simulate_input("x");
    let mut choose = |action: Box<dyn Action>| {
        cx.update(|window, cx| window.dispatch_action(action, cx));
        cx.run_until_parked();
        cx.update(|window, _| {
            let field = window.find_by_label("Name of the desk");
            field.value().unwrap_or_default().to_owned()
        })
    };
    assert_eq!(choose(Box::new(input::SelectAll)), "x");
    assert_eq!(choose(Box::new(input::Cut)), "");
    assert_eq!(choose(Box::new(input::Undo)), "x");
    assert_eq!(choose(Box::new(input::Redo)), "");
    assert_eq!(choose(Box::new(input::Paste)), "x");
    cx.simulate_keystrokes("escape");
    assert_eq!(names(cx).len(), 3);
}

#[gpui_kit::test]
fn a_different_desk_can_take_the_arrangement(cx: &mut TestAppContext) {
    let mut settings = fixtures::settings();
    settings.desks.remove(0);
    let fixture = Fixture::new(fixtures::displays(), settings, cx);
    let (_, cx) = open(panel::SIZE, cx, Panel::new);
    click("Update", cx);
    assert!(control("Update", cx).is_none());
    assert_eq!(fixture.requests(), []);
    let desk = cx.update(|_, cx| cx.global::<Settings>().desks[0].clone());
    assert_eq!(width(&desk.layout, LEFT), 1_920);
    assert_eq!(desk.name, "Reading");

    // The brightness is a part of the desk. macOS changes the brightness of the
    // built-in display itself, so this value does not count.
    let set = |name: &str, level, cx: &mut VisualTestContext| {
        fixture.desktop.update(cx, |desktop, cx| {
            desktop.set_brightness(&key(name), level, cx)
        });
        cx.run_until_parked();
    };
    set(BUILT_IN, 0.1, cx);
    assert!(control("Update", cx).is_none());
    set(RIGHT, 0.1, cx);
    assert!(control("Update", cx).is_some());
}

/// Starts a trial, and opens the question.
fn open_question(
    cx: &mut TestAppContext,
) -> (
    Fixture,
    Layout,
    Entity<Confirmation>,
    &mut VisualTestContext,
) {
    let fixture = Fixture::new(fixtures::displays(), Settings::default(), cx);
    let before = Layout::of(&fixtures::displays());
    cx.update(|cx| {
        fixture
            .desktop
            .update(cx, |desktop, cx| desktop.set_main(&key(RIGHT), cx));
    });
    fixture.trial();
    let (view, cx) = open(confirmation::SIZE, cx, Confirmation::new);
    (fixture, before, view, cx)
}

#[gpui_kit::test]
fn return_keeps_the_arrangement(cx: &mut TestAppContext) {
    let (fixture, _, _, cx) = open_question(cx);
    press("enter", cx);
    let requests = fixture.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0.main(), Some(&key(RIGHT)));
    assert_eq!(requests[0].1, Lifetime::Permanent);
    cx.executor().advance_clock(TRIAL_TIME * 2);
    cx.run_until_parked();
    assert_eq!(fixture.requests(), []);
}

#[gpui_kit::test]
fn a_held_key_does_not_answer_the_question(cx: &mut TestAppContext) {
    let (fixture, _, _, cx) = open_question(cx);
    // The key selected the new arrangement, and the question appeared while the key
    // was down.
    for key in ["enter", "space"] {
        hold_and_release(key, cx);
        assert_eq!(fixture.requests(), [], "{key}");
    }
    press("enter", cx);
    assert_eq!(fixture.requests().len(), 1);
}

#[gpui_kit::test]
fn escape_and_the_button_restore_the_earlier_arrangement(cx: &mut TestAppContext) {
    let (fixture, before, _, cx) = open_question(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(fixture.requests(), [(before.clone(), Lifetime::Permanent)]);

    fixture
        .desktop
        .update(cx, |desktop, cx| desktop.set_main(&key(RIGHT), cx));
    fixture.trial();
    cx.run_until_parked();
    // The focus is on "Keep". The key before it is "Revert".
    cx.simulate_keystrokes("shift-tab");
    press("enter", cx);
    assert_eq!(fixture.requests(), [(before, Lifetime::Permanent)]);
}

#[gpui_kit::test]
fn the_earlier_arrangement_returns_without_an_answer(cx: &mut TestAppContext) {
    let (fixture, before, _, cx) = open_question(cx);
    for second in (0..TRIAL_TIME.as_secs()).rev() {
        assert_eq!(fixture.requests(), [], "{second}");
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
    }
    assert_eq!(fixture.requests(), [(before, Lifetime::Permanent)]);
}

#[gpui_kit::test]
fn a_rejected_arrangement_has_no_question(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    let notices: Rc<std::cell::RefCell<Vec<Notice>>> = Rc::default();
    let log = notices.clone();
    cx.update(|_, cx| {
        cx.subscribe(&fixture.desktop, move |_, notice, _| {
            log.borrow_mut().push(notice.clone());
        })
        .detach();
    });
    fixture.mac.state.borrow_mut().error = Some(Error::Arrangement(1_001));
    click("step 1600", cx);
    let notices = notices.borrow();
    assert!(
        notices
            .iter()
            .any(|notice| matches!(notice, Notice::Failed(_)))
    );
    assert!(!notices.contains(&Notice::TrialStarted));
    fixture
        .desktop
        .read_with(cx, |desktop, _| assert!(desktop.trial().is_none()));
}

/// Starts the app without a window. The app reacts to the notices.
fn open_app(cx: &mut TestAppContext) -> Fixture {
    let fixture = Fixture::new(fixtures::displays(), Settings::default(), cx);
    cx.update(|cx| {
        let on_notice = |_, notice: &Notice, cx: &mut App| crate::on_notice(notice, cx);
        cx.subscribe(&fixture.desktop, on_notice).detach();
    });
    fixture
}

/// Returns the number of windows with the question.
fn questions(cx: &mut TestAppContext) -> usize {
    cx.run_until_parked();
    let windows: Vec<_> = cx
        .windows()
        .into_iter()
        .filter_map(|window| window.downcast::<Root>())
        .collect();
    windows
        .into_iter()
        .filter(|window| {
            let is_question = window.read_with(cx, |root, _| {
                root.view().clone().downcast::<Confirmation>().is_ok()
            });
            is_question.unwrap_or_default()
        })
        .count()
}

#[gpui_kit::test]
fn the_question_stays_during_the_trial(cx: &mut TestAppContext) {
    let fixture = open_app(cx);
    let set_main = |desktop: &mut Desktop, cx: &mut Context<Desktop>| {
        desktop.set_main(&key(RIGHT), cx);
    };
    fixture.desktop.update(cx, set_main);
    assert_eq!(questions(cx), 1, "the test has one display");
    let window = cx.windows()[0];
    // The windows follow each report, and a visible one stays.
    fixture.desktop.update(cx, Desktop::refresh);
    assert_eq!(questions(cx), 1);
    assert_eq!(cx.windows()[0], window);
    // Another change during the trial does not add a question.
    fixture
        .desktop
        .update(cx, |desktop, cx| desktop.set_main(&key(BUILT_IN), cx));
    assert_eq!(questions(cx), 1);

    // The question also stays while macOS rejects the earlier arrangement.
    fixture.mac.state.borrow_mut().error = Some(Error::Arrangement(1_001));
    fixture.desktop.update(cx, Desktop::revert);
    assert_eq!(questions(cx), 1);
    fixture.mac.state.borrow_mut().error = None;
    fixture.desktop.update(cx, Desktop::revert);
    assert_eq!(questions(cx), 0);

    // No display can show the question.
    fixture.desktop.update(cx, set_main);
    let displays = std::mem::take(&mut fixture.mac.state.borrow_mut().displays);
    fixture.desktop.update(cx, Desktop::refresh);
    assert_eq!(questions(cx), 0);
    fixture.mac.state.borrow_mut().displays = displays;
    fixture.desktop.update(cx, Desktop::refresh);
    assert_eq!(questions(cx), 0, "the trial ended");
}

#[gpui_kit::test]
fn a_question_without_a_trial_closes(cx: &mut TestAppContext) {
    let fixture = open_app(cx);
    // The framework creates the window after both events, for example if another
    // program opens two addresses.
    cx.update(|cx| {
        fixture
            .desktop
            .update(cx, |desktop, cx| desktop.set_main(&key(RIGHT), cx));
        fixture.desktop.update(cx, Desktop::revert);
    });
    assert_eq!(questions(cx), 0);
}

#[gpui_kit::test]
fn a_trial_disables_the_changes_without_a_question(cx: &mut TestAppContext) {
    let mut settings = fixtures::settings();
    settings.desks.remove(0);
    let fixture = Fixture::new(fixtures::displays(), settings, cx);
    let (_, cx) = open(panel::SIZE, cx, Panel::new);
    let desks = |cx: &mut VisualTestContext| self::settings(cx).desks;
    let saved = desks(cx);
    // The user can already enter a name when the trial starts.
    click("Save as desk…", cx);
    cx.simulate_input("Office");
    click("step 1600", cx);
    click("Save", cx);
    cx.simulate_keystrokes("enter");
    click("Update", cx);
    click("Cancel", cx);
    click("Save as desk…", cx);
    assert!(control("Cancel", cx).is_none());
    assert_eq!(desks(cx), saved);

    fixture.desktop.update(cx, Desktop::keep);
    cx.run_until_parked();
    click("Update", cx);
    assert_eq!(width(&desks(cx)[0].layout, LEFT), 1_600);
}

#[gpui_kit::test]
fn the_question_stays_on_during_a_trial(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_preferences(Page::General, cx);
    fixture
        .desktop
        .update(cx, |desktop, cx| desktop.set_main(&key(RIGHT), cx));
    cx.run_until_parked();
    click("Ask before keeping a change", cx);
    assert!(settings(cx).asks_before_keeping);
    fixture.desktop.update(cx, Desktop::keep);
    cx.run_until_parked();
    click("Ask before keeping a change", cx);
    assert!(!settings(cx).asks_before_keeping);
}

#[gpui_kit::test]
fn a_desk_returns_with_its_displays(cx: &mut TestAppContext) {
    let mut settings = fixtures::settings();
    settings.desks[0].brightness = vec![DisplayBrightness {
        key: key(RIGHT),
        level: 0.3,
    }];
    let fixture = Fixture::new(vec![fixtures::built_in()], settings, cx);
    // Only the built-in display has a reading.
    fixture
        ._readings
        .unbounded_send(vec![fixtures::readings().remove(2)])
        .unwrap();
    cx.run_until_parked();
    let mut displays = fixtures::displays();
    displays.rotate_right(1);
    displays[0].placement.origin = narabe_core::Point::default();
    displays[1].placement.origin.x = 1_512;
    displays[2].placement.origin.x = 3_432;
    fixture.mac.state.borrow_mut().displays = displays.clone();
    fixture.desktop.update(cx, Desktop::refresh);
    let [(layout, Lifetime::Permanent)] = &fixture.requests()[..] else {
        panic!("the desk is one request");
    };
    assert_eq!(origin(layout, BUILT_IN), (3_840, 98));
    // The thread connects the displays before it changes the brightness.
    assert_eq!(
        fixture.mac.commands(),
        [
            Command::Connect(displays),
            Command::Restore,
            Command::Change(DisplayBrightness {
                key: key(RIGHT),
                level: 0.3
            })
        ]
    );
}

#[gpui_kit::test]
fn each_report_of_macos_darkens_the_images_again(cx: &mut TestAppContext) {
    let fixture = Fixture::new(fixtures::displays(), fixtures::settings(), cx);
    fixture.desktop.update(cx, Desktop::refresh);
    assert_eq!(fixture.mac.commands(), [Command::Restore]);
    assert_eq!(fixture.requests(), []);
}

#[gpui_kit::test]
fn a_new_color_profile_checks_the_images(cx: &mut TestAppContext) {
    let fixture = Fixture::new(fixtures::displays(), fixtures::settings(), cx);
    fixture
        .desktop
        .read_with(cx, |desktop, _| desktop.check_images());
    assert_eq!(fixture.mac.commands(), [Command::Check]);
}

#[gpui_kit::test]
fn a_wake_up_restores_the_brightness(cx: &mut TestAppContext) {
    let fixture = Fixture::new(fixtures::displays(), fixtures::settings(), cx);
    fixture
        .desktop
        .read_with(cx, |desktop, _| desktop.wake_up());
    assert_eq!(fixture.mac.commands(), [Command::Restore, Command::Read]);
}

#[gpui_kit::test]
fn a_display_with_a_new_identifier_connects_again(cx: &mut TestAppContext) {
    let fixture = Fixture::new(fixtures::displays(), fixtures::settings(), cx);
    let reconnect = |id| {
        let mut displays = fixtures::displays();
        displays[1].id = id;
        fixture.mac.state.borrow_mut().displays = displays.clone();
        displays
    };
    let displays = reconnect(9);
    fixture.desktop.update(cx, Desktop::refresh);
    assert_eq!(
        fixture.mac.commands(),
        [Command::Connect(displays), Command::Restore]
    );
    // The same displays are connected, so the arrangement of the user stays.
    assert_eq!(fixture.requests(), []);

    // A change by the user reads the new identifier before the report of macOS.
    let mut displays = reconnect(10);
    fixture
        .desktop
        .update(cx, |desktop, cx| desktop.set_main(&key(RIGHT), cx));
    fixture.desktop.update(cx, Desktop::refresh);
    for (display, placement) in displays.iter_mut().zip(fixture.trial().placements) {
        display.placement = placement;
    }
    assert_eq!(
        fixture.mac.commands(),
        [Command::Connect(displays), Command::Restore]
    );
}

#[gpui_kit::test]
fn the_numbers_follow_the_positions(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_panel(cx);
    let numbers = |cx: &mut VisualTestContext| {
        fixture.desktop.read_with(cx, |desktop, _| {
            [LEFT, RIGHT, BUILT_IN].map(|name| desktop.number(&key(name)))
        })
    };
    assert_eq!(numbers(cx), [Some(1), Some(2), Some(3)]);
    click("Swap", cx);
    assert_eq!(numbers(cx), [Some(2), Some(1), Some(3)]);
    fixture.desktop.read_with(cx, |desktop, _| {
        assert_eq!(desktop.number(&DisplayKey("unknown".to_owned())), None);
    });
}

fn open_preferences(
    page: Page,
    cx: &mut TestAppContext,
) -> (Fixture, Entity<Preferences>, &mut VisualTestContext) {
    let fixture = Fixture::new(fixtures::displays(), fixtures::settings(), cx);
    let (preferences, cx) = open(preferences::SIZE, cx, move |window, cx| {
        let mut preferences = Preferences::new(window, cx);
        preferences.login_item = Rc::new(FakeLoginItem::default());
        preferences.login_status = LoginItemStatus::Off;
        preferences.show_page(page, cx);
        preferences
    });
    (fixture, preferences, cx)
}

fn settings(cx: &mut VisualTestContext) -> Settings {
    cx.update(|_, cx| cx.global::<Settings>().clone())
}

const ICON: ItemPosition = ItemPosition {
    display: 1,
    x: 900.,
    y: 24.,
};

/// Opens the panel in the window that the app creates below the icon.
fn open_below_icon(cx: &mut TestAppContext) -> AnyWindowHandle {
    cx.update(|cx| panel::open(ICON, cx));
    cx.run_until_parked();
    let [window] = cx.windows()[..] else {
        panic!("one window is open");
    };
    // The window of a test does not report its new size, and does not get the focus.
    cx.update_window(window, |_, window, cx| {
        window.bounds_changed(cx);
        window.activate_window();
    })
    .unwrap();
    cx.run_until_parked();
    window
}

#[gpui_kit::test]
fn the_panel_closes_when_another_window_gets_the_focus(cx: &mut TestAppContext) {
    let _fixture = Fixture::new(fixtures::displays(), fixtures::settings(), cx);
    let window = open_below_icon(cx);
    VisualTestContext::from_window(window, cx)
        .into_mut()
        .deactivate_window();
    assert!(cx.windows().is_empty());
}

#[gpui_kit::test]
fn another_start_of_the_app_keeps_one_panel(cx: &mut TestAppContext) {
    let _fixture = Fixture::new(fixtures::displays(), fixtures::settings(), cx);
    // The window of the first panel does not exist yet.
    cx.update(|cx| {
        panel::open(ICON, cx);
        panel::open(ICON, cx);
    });
    open_below_icon(cx);
    cx.update(panel::close);
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
}

#[gpui_kit::test]
fn the_panel_can_close_before_its_window_exists(cx: &mut TestAppContext) {
    let _fixture = Fixture::new(fixtures::displays(), fixtures::settings(), cx);
    cx.update(|cx| {
        panel::open(ICON, cx);
        panel::close(cx);
    });
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
    open_below_icon(cx);
}

/// Checks that a command in the panel opens the settings and closes the panel.
fn check_settings_replace_panel(run: impl FnOnce(&mut VisualTestContext), cx: &mut TestAppContext) {
    let _fixture = Fixture::new(fixtures::displays(), fixtures::settings(), cx);
    let panel = open_below_icon(cx);
    cx.update(|cx| {
        cx.on_action(|_: &actions::ShowSettings, cx| preferences::show(cx));
    });
    run(VisualTestContext::from_window(panel, cx).into_mut());
    cx.run_until_parked();
    let [settings] = cx.windows()[..] else {
        panic!("only the settings are open");
    };
    assert_ne!(settings, panel);
}

#[gpui_kit::test]
fn the_settings_command_closes_the_panel(cx: &mut TestAppContext) {
    check_settings_replace_panel(|cx| click("Settings", cx), cx);
}

#[gpui_kit::test]
fn the_shortcut_of_the_settings_closes_the_panel(cx: &mut TestAppContext) {
    check_settings_replace_panel(|cx| cx.simulate_keystrokes("cmd-,"), cx);
}

#[gpui_kit::test]
fn the_settings_have_three_pages(cx: &mut TestAppContext) {
    let (_, _, cx) = open_preferences(Page::General, cx);
    click("Ask before keeping a change", cx);
    assert!(!settings(cx).asks_before_keeping);
    click("Apply the desk when Narabe starts", cx);
    assert!(settings(cx).applies_desk_at_start);
    click("Shortcuts", cx);
    assert!(control("Shortcut for Brighter", cx).is_some());
    click("Desks", cx);
    assert!(control("Delete desk", cx).is_some());
}

#[gpui_kit::test]
fn a_click_on_the_text_changes_the_switch(cx: &mut TestAppContext) {
    let (_, _, cx) = open_preferences(Page::General, cx);
    let name = "Ask before keeping a change";
    let switch = at(name, cx);
    // The text is at the left edge of the row.
    let text = point(switch.x - px(400.), switch.y);
    cx.simulate_click(text, Modifiers::default());
    assert!(!settings(cx).asks_before_keeping);
    cx.simulate_click(text, Modifiers::default());
    assert!(settings(cx).asks_before_keeping);
}

#[gpui_kit::test]
fn the_keys_change_the_page_and_a_switch(cx: &mut TestAppContext) {
    let (_, _, cx) = open_preferences(Page::General, cx);
    cx.simulate_keystrokes("tab tab");
    press("space", cx);
    let is_on = settings(cx).asks_before_keeping;
    cx.simulate_keystrokes("tab");
    press("space", cx);
    assert_ne!(settings(cx).asks_before_keeping, is_on);
    cx.simulate_keystrokes("shift-tab shift-tab down");
    press("enter", cx);
    assert!(control("Shortcut for Brighter", cx).is_some());
}

#[gpui_kit::test]
fn a_change_without_a_question_is_permanent(cx: &mut TestAppContext) {
    let settings = Settings {
        asks_before_keeping: false,
        ..Settings::default()
    };
    let fixture = Fixture::new(fixtures::displays(), settings, cx);
    let (_, cx) = open(panel::SIZE, cx, Panel::new);
    click("step 1600", cx);
    let [(_, lifetime)] = fixture.requests()[..] else {
        panic!("the change is one request");
    };
    assert_eq!(lifetime, Lifetime::Permanent);
}

#[gpui_kit::test]
fn the_switch_changes_the_login_item(cx: &mut TestAppContext) {
    let (_, preferences, cx) = open_preferences(Page::General, cx);
    let status = |cx: &VisualTestContext| {
        preferences.read_with(cx, |this, _| {
            (this.login_status, this.login_error.is_some())
        })
    };
    click(LOGIN_ITEM_NAME, cx);
    assert_eq!(status(cx), (LoginItemStatus::On, false));
    click(LOGIN_ITEM_NAME, cx);
    assert_eq!(status(cx), (LoginItemStatus::Off, false));

    // macOS can block the item. The switch then shows the System Settings.
    let blocked = Rc::new(FakeLoginItem::new(LoginItemStatus::Blocked));
    let item = blocked.clone();
    preferences.update(cx, |this, cx| {
        this.login_item = item;
        this.update_login_status(cx);
    });
    cx.run_until_parked();
    click(LOGIN_ITEM_NAME, cx);
    assert_eq!(*blocked.calls.borrow(), ["show_system_settings"]);

    preferences.update(cx, |this, cx| {
        this.login_item = Rc::new(FakeLoginItem {
            error: Some("denied"),
            ..FakeLoginItem::default()
        });
        this.update_login_status(cx);
    });
    cx.run_until_parked();
    click(LOGIN_ITEM_NAME, cx);
    assert_eq!(status(cx), (LoginItemStatus::Off, true));
}

#[gpui_kit::test]
fn a_new_shortcut_replaces_another_one(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_preferences(Page::Shortcuts, cx);
    let shortcut = "⌃⌥⌘M".parse().unwrap();
    let record = |press, cx: &mut VisualTestContext| {
        click("Shortcut for Reading", cx);
        assert!(fixture.mac.press(press));
        cx.run_until_parked();
    };
    record(KeyPress::Shortcut(shortcut), cx);
    assert_eq!(settings(cx).target(shortcut), Some(ShortcutTarget::Desk(2)));

    // Escape keeps the shortcut, and Delete removes it.
    record(KeyPress::Cancel, cx);
    assert_eq!(settings(cx).target(shortcut), Some(ShortcutTarget::Desk(2)));
    record(KeyPress::Remove, cx);
    assert_eq!(settings(cx).target(shortcut), None);
    assert!(
        !settings(cx)
            .shortcuts
            .contains_key(&settings::Command::MatchTextSizes)
    );
}

#[gpui_kit::test]
fn the_recording_waits_for_a_complete_shortcut(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_preferences(Page::Shortcuts, cx);
    let quit = "⌘Q".parse().unwrap();
    // Without a recording, the menus get the keys.
    assert!(!fixture.mac.press(KeyPress::Shortcut(quit)));
    click("Shortcut for Reading", cx);
    assert!(fixture.mac.press(KeyPress::Other));
    cx.run_until_parked();
    assert!(fixture.mac.press(KeyPress::Shortcut(quit)));
    // Only the first shortcut counts.
    let late = "⌘W".parse().unwrap();
    assert!(fixture.mac.press(KeyPress::Shortcut(late)));
    cx.run_until_parked();
    assert_eq!(settings(cx).target(quit), Some(ShortcutTarget::Desk(2)));
    assert_eq!(settings(cx).target(late), None);
    assert!(!fixture.mac.press(KeyPress::Other));
}

#[gpui_kit::test]
fn each_end_of_the_recording_returns_the_keys_to_the_menus(cx: &mut TestAppContext) {
    let (fixture, preferences, cx) = open_preferences(Page::Shortcuts, cx);
    let is_recording = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        fixture.mac.press(KeyPress::Other)
    };
    let record = |cx: &mut VisualTestContext| {
        click("Shortcut for Reading", cx);
        assert!(is_recording(cx));
    };
    record(cx);
    fixture.mac.press(KeyPress::Cancel);
    assert!(!is_recording(cx));

    // The user selects the menu item with the pointer.
    record(cx);
    cx.dispatch_action(actions::CloseWindow);
    assert!(!is_recording(cx));

    record(cx);
    click("General", cx);
    assert!(!is_recording(cx));
    click("Shortcuts", cx);

    cx.update(|window, _| window.activate_window());
    record(cx);
    cx.deactivate_window();
    assert!(!is_recording(cx));

    record(cx);
    drop(preferences);
    cx.update(|window, _| window.remove_window());
    assert!(!is_recording(cx));
}

#[gpui_kit::test]
fn a_failed_recording_keeps_the_shortcut(cx: &mut TestAppContext) {
    let (fixture, _preferences, cx) = open_preferences(Page::Shortcuts, cx);
    fixture.mac.state.borrow_mut().can_record = false;
    let before = settings(cx);
    click("Shortcut for Reading", cx);
    assert!(!fixture.mac.press(KeyPress::Other));
    assert!(control("recording error", cx).is_some());
    assert_eq!(settings(cx), before);

    // The next recording succeeds.
    fixture.mac.state.borrow_mut().can_record = true;
    click("Shortcut for Reading", cx);
    assert!(fixture.mac.press(KeyPress::Other));
    assert!(control("recording error", cx).is_none());
}

#[gpui_kit::test]
fn the_settings_show_the_active_shortcuts_of_macos(cx: &mut TestAppContext) {
    let (fixture, preferences, cx) = open_preferences(Page::Shortcuts, cx);
    let set = |texts: &[&str], cx: &mut VisualTestContext| {
        let shortcuts = texts.iter().map(|text| text.parse().unwrap()).collect();
        fixture.mac.state.borrow_mut().system_shortcuts = Ok(shortcuts);
        preferences.update(cx, |this, cx| this.update_system_shortcuts(cx));
    };
    let conflict = |text: &str, cx: &VisualTestContext| {
        let shortcut = text.parse().unwrap();
        preferences.read_with(cx, |this, _| this.conflict(shortcut))
    };
    // The user turned the shortcut of Spotlight off.
    set(&["F11", "⇧⌘3"], cx);
    assert_eq!(conflict("⌘Space", cx), None);
    assert_eq!(
        conflict("⇧⌘3", cx).as_deref(),
        Some(
            "macOS uses ⇧⌘3, by default for screenshots. Choose other keys, or change the \
             shortcut in System Settings > Keyboard > Keyboard Shortcuts."
        )
    );
    // The app does not know the use of the other shortcuts.
    assert_eq!(
        conflict("F11", cx).as_deref(),
        Some(
            "macOS uses F11. Choose other keys, or change the shortcut in System Settings > \
             Keyboard > Keyboard Shortcuts."
        )
    );

    let has_conflict = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        control("conflict", cx).is_some()
    };
    assert!(!has_conflict(cx));
    // A command already has the shortcut that the user now gives to macOS.
    set(&["⌃⌥⌘M"], cx);
    assert!(has_conflict(cx));
}

#[gpui_kit::test]
fn the_settings_explain_unknown_shortcuts_of_macos(cx: &mut TestAppContext) {
    let (fixture, preferences, cx) = open_preferences(Page::Shortcuts, cx);
    assert!(control("unknown shortcuts", cx).is_none());
    fixture.mac.state.borrow_mut().system_shortcuts = Err(Error::SystemShortcuts(-108));
    preferences.update(cx, |this, cx| this.update_system_shortcuts(cx));
    cx.run_until_parked();
    assert!(control("unknown shortcuts", cx).is_some());
}

#[gpui_kit::test]
fn the_settings_rename_and_delete_a_desk(cx: &mut TestAppContext) {
    let (_, _, cx) = open_preferences(Page::Desks, cx);
    let names = |cx: &mut VisualTestContext| -> Vec<String> {
        settings(cx)
            .desks
            .into_iter()
            .map(|desk| desk.name)
            .collect()
    };
    // The first key moves the focus to the list of the pages.
    cx.simulate_keystrokes("tab tab cmd-a");
    cx.simulate_input("Office");
    assert_eq!(names(cx), ["Office", "Reading"]);
    // An empty name and the name of another desk stay in the field.
    cx.simulate_keystrokes("cmd-a backspace");
    assert_eq!(names(cx), ["Office", "Reading"]);
    cx.simulate_input("Reading");
    assert_eq!(names(cx), ["Readin", "Reading"]);

    // The switch and the button of the last desk are the last ones with their
    // names.
    click("Apply when these displays are connected", cx);
    assert!(settings(cx).desks[1].is_automatic);
    click("Delete desk", cx);
    assert_eq!(names(cx).len(), 2);
    click("Cancel", cx);
    click("Delete desk", cx);
    click("Delete", cx);
    assert_eq!(names(cx), ["Readin"]);
}

#[gpui_kit::test]
fn escape_works_after_a_button_or_a_field_disappears(cx: &mut TestAppContext) {
    let (_, _, cx) = open_preferences(Page::Desks, cx);
    // The keys pass the list of the pages and the name of the first desk.
    cx.simulate_keystrokes("tab tab tab");
    press("enter", cx);
    assert!(control("Cancel", cx).is_some());
    cx.simulate_keystrokes("escape");
    assert!(control("Cancel", cx).is_none());

    // The focus is in the name of the desk that disappears.
    click("Name of the desk", cx);
    click("Delete desk", cx);
    click("Delete", cx);
    assert_eq!(settings(cx).desks.len(), 1);
    assert_eq!(cx.windows().len(), 1);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

#[gpui_kit::test]
fn the_app_explains_a_wrong_address(cx: &mut TestAppContext) {
    let fixture = Fixture::new(fixtures::displays(), fixtures::settings(), cx);
    let mut run = |url: &str| {
        let request = narabe_core::Request::from_url(url).map_err(|error| error.to_string())?;
        fixture
            .desktop
            .update(cx, |desktop, cx| desktop.handle_request(request, cx))
    };
    assert_eq!(run("narabe://desk?name=reading"), Ok(()));
    assert_eq!(
        run("narabe://size?display=main&width=1920&text=larger"),
        Err("The option text conflicts with another option".to_owned())
    );
    assert_eq!(
        run("narabe://desk?name=Kitchen"),
        Err("You have no desk with the name Kitchen".to_owned())
    );
}
