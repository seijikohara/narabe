//! Tests of the trial and of the desks on a fake Mac.

use std::{cell::RefCell, rc::Rc};

use futures_channel::mpsc::UnboundedSender;
use gpui_kit::TestAppContext;
use narabe_core::{GAP_TIME, MAXIMUM_REPETITIONS, RESTORE_ATTEMPTS, TRIAL_TIME};

use super::*;
use crate::{
    brightness,
    fixtures::{self, BUILT_IN, FakeMac, LEFT, RIGHT, key},
    settings::DimmedLevel,
};

/// The app on a fake Mac.
struct Fixture<'a> {
    mac: FakeMac,
    desktop: Entity<Desktop>,
    notices: Rc<RefCell<Vec<Notice>>>,
    cx: &'a mut TestAppContext,
    readings: UnboundedSender<Vec<Reading>>,
}

impl<'a> Fixture<'a> {
    fn new(settings: Settings, cx: &'a mut TestAppContext) -> Self {
        Self::with_readings(settings, fixtures::readings(), cx)
    }

    fn with_readings(settings: Settings, first: Vec<Reading>, cx: &'a mut TestAppContext) -> Self {
        Self::on_mac(FakeMac::new(fixtures::displays()), settings, first, cx)
    }

    fn on_mac(
        mac: FakeMac,
        settings: Settings,
        first: Vec<Reading>,
        cx: &'a mut TestAppContext,
    ) -> Self {
        let notices: Rc<RefCell<Vec<Notice>>> = Rc::default();
        let log = notices.clone();
        let (desktop, readings) = cx.update(|cx| {
            cx.set_global(settings);
            let (desktop, readings) = mac.desktop(cx);
            cx.subscribe(&desktop, move |_, notice, _| {
                log.borrow_mut().push(notice.clone());
            })
            .detach();
            (desktop, readings)
        });
        let is_first =
            |command: &brightness::Command| matches!(command, brightness::Command::Connect(_));
        assert!(mac.commands().iter().all(is_first));
        readings.unbounded_send(first).unwrap();
        cx.run_until_parked();
        Self {
            mac,
            desktop,
            notices,
            cx,
            readings,
        }
    }

    /// Starts a trial in which the right display is the main display. Returns the
    /// arrangements before and during the trial.
    fn with_trial(cx: &'a mut TestAppContext) -> (Self, Layout, Layout) {
        let mut fixture = Self::new(Settings::default(), cx);
        let before = fixture.layout();
        fixture.update(|desktop, cx| desktop.set_main(&key(RIGHT), cx));
        assert!(fixture.has_trial());
        let after = fixture.layout();
        assert_eq!(fixture.requests(), [(after.clone(), Lifetime::UntilQuit)]);
        assert_eq!(fixture.notices(), [Notice::TrialStarted]);
        (fixture, before, after)
    }

    fn update<R>(&mut self, change: impl FnOnce(&mut Desktop, &mut Context<Desktop>) -> R) -> R {
        let result = self.desktop.update(self.cx, change);
        self.cx.run_until_parked();
        result
    }

    /// Changes the displays, and reports it as macOS does.
    fn report(&mut self, displays: Vec<Display>) {
        self.mac.state.borrow_mut().displays = displays;
        self.update(Desktop::refresh);
    }

    /// Reports the brightness of the right display. The app darkens its image.
    fn read(&mut self, method: BrightnessMethod, level: f32) {
        let mut readings = fixtures::readings();
        readings[1].method = method;
        readings[1].level = Some(level);
        self.readings.unbounded_send(readings).unwrap();
        self.cx.run_until_parked();
    }

    /// Returns the saved brightness of the darkened images.
    fn saved_dimming(&self) -> Vec<(DisplayKey, f32)> {
        let settings = self.cx.read(|cx| cx.global::<Settings>().clone());
        let levels = settings.dimming.into_iter();
        levels.map(|(key, level)| (key, level.into())).collect()
    }

    fn advance(&mut self, time: Duration) {
        self.cx.executor().advance_clock(time);
        self.cx.run_until_parked();
    }

    fn layout(&self) -> Layout {
        self.desktop
            .read_with(self.cx, |desktop, _| desktop.layout())
    }

    fn has_trial(&self) -> bool {
        self.desktop
            .read_with(self.cx, |desktop, _| desktop.trial().is_some())
    }

    /// Returns the accepted requests since the last call.
    fn requests(&self) -> Vec<(Layout, Lifetime)> {
        mem::take(&mut self.mac.state.borrow_mut().requests)
    }

    fn notices(&self) -> Vec<Notice> {
        self.notices.take()
    }

    fn failures(&self) -> Vec<String> {
        let notices = self.notices().into_iter();
        notices
            .filter_map(|notice| match notice {
                Notice::Failed(message) => Some(message),
                _ => None,
            })
            .collect()
    }

    fn brightness_changes(&self) -> usize {
        self.brightness_levels().len()
    }

    fn brightness_levels(&self) -> Vec<(DisplayKey, f32)> {
        let commands = self.mac.commands().into_iter();
        commands
            .filter_map(|command| match command {
                brightness::Command::Change(change) => Some((change.key, change.level)),
                _ => None,
            })
            .collect()
    }

    fn reject_requests(&self, is_rejected: bool) {
        self.mac.state.borrow_mut().error = is_rejected.then_some(Error::Arrangement(1_001));
    }
}

/// Returns the displays of an arrangement. The displays that it does not contain are
/// not connected.
fn displays_with(layout: &Layout) -> Vec<Display> {
    let mut displays = fixtures::displays();
    displays.retain_mut(|display| {
        let placement = layout.placement(&display.key);
        if let Some(placement) = placement {
            display.placement = placement.clone();
        }
        placement.is_some()
    });
    displays
}

/// Returns the part of an arrangement for the displays with these names.
fn part(layout: &Layout, names: &[&str]) -> Layout {
    let mut displays = fixtures::displays();
    displays.retain(|display| names.contains(&display.key.0.as_str()));
    layout.for_displays(&displays)
}

/// Returns settings with an automatic desk. The desk contains a brightness.
fn settings_with_desk() -> Settings {
    let mut settings = fixtures::settings();
    settings.desks.truncate(1);
    settings.desks[0].brightness = vec![DisplayBrightness {
        key: key(RIGHT),
        level: 0.3,
    }];
    settings
}

#[gpui_kit::test]
fn a_rejected_restoration_starts_again(cx: &mut TestAppContext) {
    let (mut fixture, before, after) = Fixture::with_trial(cx);
    fixture.reject_requests(true);
    fixture.advance(TRIAL_TIME);
    assert!(fixture.has_trial());
    assert_eq!(fixture.layout(), after);
    // The user sees the reason once.
    fixture.advance(SECOND);
    assert_eq!(fixture.failures().len(), 1);

    fixture.reject_requests(false);
    fixture.advance(SECOND);
    assert_eq!(fixture.requests(), [(before, Lifetime::Permanent)]);
    assert!(!fixture.has_trial());
    assert_eq!(fixture.notices(), [Notice::TrialEnded]);
    fixture.advance(TRIAL_TIME);
    assert_eq!(fixture.requests(), []);
}

#[gpui_kit::test]
fn macos_restores_its_arrangement_after_the_last_attempt(cx: &mut TestAppContext) {
    let (mut fixture, before, _) = Fixture::with_trial(cx);
    fixture.reject_requests(true);
    fixture.update(Desktop::revert);
    for attempt in 1..RESTORE_ATTEMPTS {
        assert_eq!(fixture.mac.state.borrow().restorations, 0, "{attempt}");
        fixture.advance(SECOND);
    }
    assert_eq!(fixture.mac.state.borrow().restorations, 1);
    assert_eq!(fixture.layout(), before);
    assert!(!fixture.has_trial());
    assert!(fixture.notices().contains(&Notice::Recovered));
}

#[gpui_kit::test]
fn a_trial_without_a_way_back_stays(cx: &mut TestAppContext) {
    let (mut fixture, before, _) = Fixture::with_trial(cx);
    fixture.reject_requests(true);
    fixture.mac.state.borrow_mut().can_restore = false;
    fixture.advance(TRIAL_TIME * 2);
    assert!(fixture.has_trial());
    assert_eq!(fixture.mac.state.borrow().restorations, 1);
    let failures = fixture.failures();
    assert_eq!(failures.last().map(String::as_str), Some(NO_WAY_BACK));
    // Each report permits another attempt, without another message.
    fixture.update(Desktop::refresh);
    assert_eq!(fixture.failures(), [""; 0]);

    fixture.reject_requests(false);
    assert!(fixture.update(Desktop::revert));
    assert_eq!(fixture.requests(), [(before, Lifetime::Permanent)]);
    assert!(!fixture.has_trial());
}

#[gpui_kit::test]
fn a_missing_display_does_not_prevent_the_way_back(cx: &mut TestAppContext) {
    let (mut fixture, before, _) = Fixture::with_trial(cx);
    // The time ends before macOS reports the change.
    fixture.mac.state.borrow_mut().disconnect(RIGHT);
    fixture.advance(TRIAL_TIME);
    let rest = part(&before, &[LEFT, BUILT_IN]);
    assert_eq!(fixture.requests(), [(rest, Lifetime::UntilQuit)]);
    assert!(!fixture.has_trial());
    assert_eq!(
        fixture.mac.state.borrow().permanent,
        before,
        "a part does not replace the arrangement of all displays"
    );

    // The display returns with the arrangement of the trial, before the report.
    fixture.report(displays_with(&before));
    assert_eq!(fixture.requests(), []);
}

#[gpui_kit::test]
fn other_displays_end_the_trial(cx: &mut TestAppContext) {
    let (mut fixture, before, after) = Fixture::with_trial(cx);
    let rest = part(&before, &[LEFT, BUILT_IN]);
    let changed_rest = part(&after, &[LEFT, BUILT_IN]);
    let mut displays = displays_with(&changed_rest);
    // The main display had another size during the trial.
    displays[0].placement.mode = displays[0].modes[0].key;
    fixture.report(displays);
    assert_eq!(fixture.requests(), [(rest.clone(), Lifetime::UntilQuit)]);
    assert_eq!(fixture.layout(), rest);
    assert!(!fixture.has_trial());

    // macOS can show the arrangement of the trial again. The user connects the cable
    // after more than the short gap.
    fixture.advance(GAP_TIME * 2);
    fixture.report(displays_with(&after));
    assert_eq!(fixture.requests(), [(before, Lifetime::Permanent)]);
}

#[gpui_kit::test]
fn a_trial_without_displays_waits_for_the_first_one(cx: &mut TestAppContext) {
    let (mut fixture, before, after) = Fixture::with_trial(cx);
    fixture.report(Vec::new());
    fixture.advance(TRIAL_TIME * 10);
    assert!(fixture.has_trial());
    assert_eq!(fixture.requests(), []);
    fixture.report(displays_with(&part(&after, &[RIGHT])));
    let rest = part(&before, &[RIGHT]);
    assert_eq!(rest.main(), Some(&key(RIGHT)));
    assert_eq!(fixture.requests(), [(rest, Lifetime::UntilQuit)]);
    assert!(!fixture.has_trial());
}

#[gpui_kit::test]
fn a_rejected_second_change_restores_the_arrangement(cx: &mut TestAppContext) {
    let (mut fixture, before, after) = Fixture::with_trial(cx);
    let mut layout = after;
    layout.set_main(&key(BUILT_IN));
    fixture.mac.state.borrow_mut().rejected = Some(layout.clone());
    fixture.update(|desktop, cx| desktop.change(layout, cx));
    assert_eq!(fixture.requests(), [(before, Lifetime::Permanent)]);
    assert!(!fixture.has_trial());
}

#[gpui_kit::test]
fn a_desk_replaces_the_arrangement_before_the_trial(cx: &mut TestAppContext) {
    let (mut fixture, before, _) = Fixture::with_trial(cx);
    let desk = fixtures::desks().remove(1);
    assert!(fixture.update(|desktop, cx| desktop.apply_desk(&desk, cx)));
    assert_eq!(
        fixture.requests(),
        [
            (before, Lifetime::Permanent),
            (desk.layout, Lifetime::Permanent)
        ]
    );
    assert!(!fixture.has_trial());
    fixture.advance(TRIAL_TIME);
    assert_eq!(fixture.requests(), []);
}

#[gpui_kit::test]
fn a_rejected_desk_leaves_a_confirmed_arrangement(cx: &mut TestAppContext) {
    let (mut fixture, before, _) = Fixture::with_trial(cx);
    let mut desk = fixtures::desks().remove(1);
    desk.brightness = settings_with_desk().desks.remove(0).brightness;
    fixture.mac.state.borrow_mut().rejected = Some(desk.layout.clone());
    assert!(!fixture.update(|desktop, cx| desktop.apply_desk(&desk, cx)));
    assert_eq!(fixture.layout(), before);
    assert_eq!(fixture.failures().len(), 1);
    assert_eq!(fixture.brightness_changes(), 0);

    // The trial continues if the earlier arrangement also fails.
    fixture.update(|desktop, cx| desktop.set_main(&key(RIGHT), cx));
    fixture.reject_requests(true);
    assert!(!fixture.update(|desktop, cx| desktop.apply_desk(&desk, cx)));
    assert!(fixture.has_trial());
    fixture.reject_requests(false);
    fixture.advance(SECOND);
    assert_eq!(fixture.layout(), before);
}

#[gpui_kit::test]
fn a_desk_for_other_displays_does_not_end_the_trial(cx: &mut TestAppContext) {
    let (mut fixture, _, after) = Fixture::with_trial(cx);
    let mut desk = fixtures::desks().remove(1);
    desk.layout.placements.pop();
    assert!(!fixture.update(|desktop, cx| desktop.apply_desk(&desk, cx)));
    assert!(fixture.has_trial());
    assert_eq!(fixture.layout(), after);
}

#[gpui_kit::test]
fn keep_confirms_what_the_displays_show(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(Settings::default(), cx);
    // macOS selects another size for the source of the mirror.
    fixture.mac.state.borrow_mut().adjustment = Some(|displays| {
        displays[0].placement.mode = displays[0].modes[0].key;
    });
    fixture.update(|desktop, cx| desktop.set_mirror(&key(BUILT_IN), Some(&key(LEFT)), cx));
    let [(requested, _)] = &fixture.requests()[..] else {
        panic!("the change is one request");
    };
    let actual = fixture.layout();
    assert_ne!(*requested, actual);
    fixture.update(Desktop::keep);
    assert_eq!(fixture.requests(), [(actual.clone(), Lifetime::Permanent)]);
    assert_eq!(fixture.mac.state.borrow().permanent, actual);
    assert!(!fixture.has_trial());
}

#[gpui_kit::test]
fn a_rejected_confirmation_restores_the_arrangement(cx: &mut TestAppContext) {
    let (mut fixture, before, after) = Fixture::with_trial(cx);
    fixture.mac.state.borrow_mut().rejected = Some(after);
    fixture.update(Desktop::keep);
    assert_eq!(fixture.requests(), [(before, Lifetime::Permanent)]);
    assert!(!fixture.has_trial());
    assert_eq!(fixture.failures().len(), 1);
}

#[gpui_kit::test]
fn a_desk_never_contains_an_arrangement_of_a_trial(cx: &mut TestAppContext) {
    let (mut fixture, _, _) = Fixture::with_trial(cx);
    let desks = fixtures::desks();
    fixture.cx.update(|cx| {
        settings::change(cx, |settings| settings.desks = fixtures::desks());
    });
    let save = |fixture: &mut Fixture<'_>| {
        fixture.update(|desktop, cx| {
            desktop.save_desk("Office".to_owned(), cx);
            desktop.update_desk(2, cx);
            cx.global::<Settings>().desks.clone()
        })
    };
    assert_eq!(save(&mut fixture), desks);
    fixture.update(Desktop::keep);
    let saved = save(&mut fixture);
    assert_eq!(saved.len(), 3);
    assert_eq!(saved[1].layout, fixture.layout());
}

#[gpui_kit::test]
fn a_change_without_a_question_ends_the_trial(cx: &mut TestAppContext) {
    let (mut fixture, before, after) = Fixture::with_trial(cx);
    fixture.cx.update(|cx| {
        settings::change(cx, |settings| settings.asks_before_keeping = false);
    });
    let mut layout = after;
    layout.set_main(&key(BUILT_IN));
    fixture.update(|desktop, cx| desktop.change(layout.clone(), cx));
    assert_eq!(
        fixture.requests(),
        [
            (before, Lifetime::Permanent),
            (layout.clone(), Lifetime::Permanent)
        ]
    );
    fixture.advance(TRIAL_TIME * 2);
    assert_eq!(fixture.layout(), layout);
    assert_eq!(fixture.requests(), []);
}

#[gpui_kit::test]
fn a_failed_reading_changes_nothing(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(settings_with_desk(), cx);
    let set_error = |fixture: &Fixture<'_>, error| {
        fixture.mac.state.borrow_mut().reading_error = error;
    };
    set_error(&fixture, Some(Error::Displays(1_000)));
    fixture.update(Desktop::refresh);
    let count = |fixture: &Fixture<'_>| {
        let displays = |desktop: &Desktop, _: &App| desktop.displays().len();
        fixture.desktop.read_with(fixture.cx, displays)
    };
    assert_eq!(count(&fixture), 3);
    assert_eq!(fixture.mac.commands(), []);

    // macOS sends no other report, so the app reads the displays again itself.
    fixture.mac.state.borrow_mut().disconnect(RIGHT);
    set_error(&fixture, None);
    fixture.advance(SECOND);
    assert_eq!(count(&fixture), 2);
    assert_eq!(fixture.requests(), []);
    assert_eq!(fixture.failures(), [""; 0]);
}

#[gpui_kit::test]
fn a_short_gap_keeps_the_changes_of_the_user(cx: &mut TestAppContext) {
    let mut settings = settings_with_desk();
    settings.asks_before_keeping = false;
    let mut fixture = Fixture::new(settings, cx);
    let desk = fixture.layout();
    fixture.update(|desktop, cx| desktop.set_main(&key(RIGHT), cx));
    let changed = fixture.layout();
    fixture.requests();

    // The Mac sleeps, and macOS restores the arrangement itself.
    fixture.report(Vec::new());
    fixture.advance(GAP_TIME / 2);
    fixture.report(displays_with(&changed));
    assert_eq!(fixture.requests(), []);

    // macOS forgets the arrangement. The displays return one after the other.
    fixture.report(Vec::new());
    fixture.report(displays_with(&part(&desk, &[LEFT])));
    fixture.advance(GAP_TIME / 2);
    fixture.report(displays_with(&desk));
    assert_eq!(fixture.requests(), [(changed.clone(), Lifetime::Permanent)]);
    assert_eq!(fixture.layout(), changed);
    assert_eq!(fixture.brightness_changes(), 0);
    assert_eq!(fixture.notices(), []);

    // After a longer time, the user connected the displays again.
    fixture.report(Vec::new());
    fixture.advance(GAP_TIME * 2);
    fixture.report(displays_with(&changed));
    assert_eq!(fixture.requests(), [(desk, Lifetime::Permanent)]);
    assert_eq!(fixture.brightness_changes(), 1);
    assert_eq!(fixture.notices(), [Notice::Restored("Studio".to_owned())]);
}

#[gpui_kit::test]
fn a_display_that_rejects_its_mode_gets_no_endless_arrangement(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(settings_with_desk(), cx);
    let desk = fixture.layout();
    let mut other = desk.clone();
    other.set_main(&key(BUILT_IN));
    let mut reconnect = |gap| {
        fixture.report(displays_with(&part(&desk, &[LEFT, BUILT_IN])));
        fixture.advance(gap);
        fixture.report(displays_with(&other));
        (fixture.requests().len(), fixture.failures())
    };
    // The first gap is longer, so the app applies the desk. The next gaps are short,
    // so it restores the arrangement of the desk.
    for gap in [GAP_TIME + SECOND, SECOND, SECOND] {
        assert_eq!(reconnect(gap), (1, vec![]));
    }
    let stopped = (0, vec![REPEATED_CONNECTION.to_owned()]);
    assert_eq!(MAXIMUM_REPETITIONS, 3);
    assert_eq!(reconnect(GAP_TIME + SECOND), stopped);
    // The arrangement of macOS is the last one now, so nothing changes.
    assert_eq!(reconnect(SECOND), (0, vec![]));
    assert_eq!(reconnect(narabe_core::REPETITION_TIME), (1, vec![]));
}

#[gpui_kit::test]
fn a_rejected_automatic_desk_has_no_success_message(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(settings_with_desk(), cx);
    let displays = displays_with(&fixture.layout());
    fixture.report(Vec::new());
    fixture.advance(GAP_TIME * 2);
    fixture.reject_requests(true);
    fixture.report(displays);
    let message = Error::Arrangement(1_001).to_string();
    assert_eq!(fixture.notices(), [Notice::Failed(message)]);
    assert_eq!(fixture.brightness_changes(), 0);
}

/// Starts the app while the right display is the main display. Returns also the
/// current arrangement and the one of the desk.
fn start_with_desk(
    change: impl FnOnce(&mut Settings),
    cx: &mut TestAppContext,
) -> (Fixture<'_>, Layout, Layout) {
    let mut settings = settings_with_desk();
    settings.applies_desk_at_start = true;
    change(&mut settings);
    let desk = settings.desks[0].layout.clone();
    let mut fixture = Fixture::new(settings, cx);
    let mut current = desk.clone();
    current.set_main(&key(RIGHT));
    fixture.mac.state.borrow_mut().displays = displays_with(&current);
    fixture.update(|desktop, cx| desktop.read_displays(cx));
    (fixture, current, desk)
}

#[gpui_kit::test]
fn the_app_asks_about_the_desk_at_its_start(cx: &mut TestAppContext) {
    let (mut fixture, _, desk) = start_with_desk(|_| (), cx);
    fixture.update(Desktop::apply_desk_at_start);
    assert_eq!(fixture.requests(), [(desk.clone(), Lifetime::UntilQuit)]);
    let restored = Notice::Restored("Studio".to_owned());
    assert_eq!(fixture.notices(), [Notice::TrialStarted, restored]);
    // The answer also decides about the brightness.
    assert_eq!(fixture.brightness_levels(), []);
    fixture.update(Desktop::keep);
    assert_eq!(fixture.requests(), [(desk, Lifetime::Permanent)]);
    assert_eq!(fixture.brightness_levels(), [(key(RIGHT), 0.3)]);

    // The brightness of the desk does not return after the next change.
    fixture.update(|desktop, cx| desktop.set_main(&key(BUILT_IN), cx));
    fixture.update(Desktop::keep);
    assert_eq!(fixture.brightness_levels(), []);
}

#[gpui_kit::test]
fn without_an_answer_the_desk_of_the_start_has_no_effect(cx: &mut TestAppContext) {
    let (mut fixture, current, _) = start_with_desk(|_| (), cx);
    fixture.update(Desktop::apply_desk_at_start);
    fixture.advance(TRIAL_TIME * 2);
    assert!(!fixture.has_trial());
    assert_eq!(fixture.layout(), current);
    fixture.update(|desktop, cx| desktop.set_main(&key(BUILT_IN), cx));
    fixture.update(Desktop::keep);
    assert_eq!(fixture.brightness_levels(), []);
}

#[gpui_kit::test]
fn the_desk_of_the_start_follows_the_settings(cx: &mut TestAppContext) {
    let (mut fixture, _, desk) = start_with_desk(|_| (), cx);
    let mut start = |change: fn(&mut Settings)| {
        fixture.cx.update(|cx| settings::change(cx, change));
        fixture.update(Desktop::apply_desk_at_start);
        (fixture.requests(), fixture.brightness_levels())
    };
    let nothing = (Vec::new(), Vec::new());
    assert_eq!(
        start(|settings| settings.applies_desk_at_start = false),
        nothing
    );
    // The user turned the automatic application of the desk off.
    let is_manual = |settings: &mut Settings| {
        settings.applies_desk_at_start = true;
        settings.desks[0].is_automatic = false;
    };
    assert_eq!(start(is_manual), nothing);
    let without_question = |settings: &mut Settings| {
        settings.desks[0].is_automatic = true;
        settings.asks_before_keeping = false;
    };
    let levels = vec![(key(RIGHT), 0.3)];
    let requests = vec![(desk, Lifetime::Permanent)];
    assert_eq!(start(without_question), (requests, levels.clone()));
    // The displays already have the arrangement of the desk.
    assert_eq!(start(|_| ()), (Vec::new(), levels));
}

#[gpui_kit::test]
fn a_rejected_desk_at_the_start_changes_nothing(cx: &mut TestAppContext) {
    let (mut fixture, current, _) = start_with_desk(|_| (), cx);
    fixture.reject_requests(true);
    fixture.update(Desktop::apply_desk_at_start);
    let message = Error::Arrangement(1_001).to_string();
    assert_eq!(fixture.notices(), [Notice::Failed(message)]);
    assert_eq!(fixture.brightness_levels(), []);
    assert!(!fixture.has_trial());
    assert_eq!(fixture.layout(), current);
}

#[gpui_kit::test]
fn the_desk_of_the_start_needs_its_displays(cx: &mut TestAppContext) {
    let (mut fixture, current, _) = start_with_desk(|_| (), cx);
    let others = displays_with(&part(&current, &[LEFT, BUILT_IN]));
    fixture.mac.state.borrow_mut().displays = others;
    fixture.update(|desktop, cx| desktop.read_displays(cx));
    fixture.update(Desktop::apply_desk_at_start);
    assert_eq!(fixture.requests(), []);
    assert_eq!(fixture.notices(), []);
}

/// Starts the app while the right display is the main display. macOS reports `first`,
/// and one second later all displays. Returns also the current arrangement and the one
/// of the desk.
fn start_without_displays(
    first: Result<Vec<Display>, Error>,
    applies_desk_at_start: bool,
    cx: &mut TestAppContext,
) -> (Fixture<'_>, Layout, Layout) {
    let mut settings = settings_with_desk();
    settings.applies_desk_at_start = applies_desk_at_start;
    let desk = settings.desks[0].layout.clone();
    let mut current = desk.clone();
    current.set_main(&key(RIGHT));
    let mac = FakeMac::new(first.clone().unwrap_or_default());
    mac.state.borrow_mut().reading_error = first.err();
    let mut fixture = Fixture::on_mac(mac, settings, Vec::new(), cx);
    fixture.update(Desktop::apply_desk_at_start);
    fixture.mac.state.borrow_mut().reading_error = None;
    fixture.mac.state.borrow_mut().displays = displays_with(&current);
    fixture.advance(SECOND);
    (fixture, current, desk)
}

#[gpui_kit::test]
fn a_failed_first_reading_does_not_apply_the_desk(cx: &mut TestAppContext) {
    let failure = Err(Error::Displays(1_000));
    let (mut fixture, current, desk) = start_without_displays(failure, false, cx);
    assert_eq!(fixture.layout(), current);
    fixture.update(Desktop::refresh);
    assert_eq!(fixture.requests(), []);
    assert_eq!(fixture.notices(), []);
    assert_eq!(fixture.brightness_levels(), []);

    // The next connection applies the desk.
    fixture.report(Vec::new());
    fixture.advance(GAP_TIME * 2);
    fixture.report(displays_with(&current));
    assert_eq!(fixture.requests(), [(desk, Lifetime::Permanent)]);
}

#[gpui_kit::test]
fn a_failed_first_reading_delays_the_question_about_the_desk(cx: &mut TestAppContext) {
    let failure = Err(Error::Displays(1_000));
    let (mut fixture, _, desk) = start_without_displays(failure, true, cx);
    assert!(fixture.has_trial());
    assert_eq!(fixture.requests(), [(desk, Lifetime::UntilQuit)]);
    let restored = Notice::Restored("Studio".to_owned());
    assert_eq!(fixture.notices(), [Notice::TrialStarted, restored]);
    assert_eq!(fixture.brightness_levels(), []);
    fixture.update(Desktop::keep);
    assert_eq!(fixture.brightness_levels(), [(key(RIGHT), 0.3)]);
}

#[gpui_kit::test]
fn the_first_display_of_a_mac_without_displays_is_a_connection(cx: &mut TestAppContext) {
    let (mut fixture, _, desk) = start_without_displays(Ok(Vec::new()), false, cx);
    fixture.update(Desktop::refresh);
    assert_eq!(fixture.requests(), [(desk, Lifetime::Permanent)]);
}

#[gpui_kit::test]
fn a_choice_during_the_question_replaces_the_brightness_of_the_desk(cx: &mut TestAppContext) {
    let (mut fixture, _, _) = start_with_desk(|_| (), cx);
    fixture.update(Desktop::apply_desk_at_start);
    fixture.update(|desktop, cx| desktop.set_brightness(&key(RIGHT), 0.6, cx));
    fixture.update(Desktop::keep);
    assert_eq!(fixture.brightness_levels(), [(key(RIGHT), 0.6)]);
}

#[gpui_kit::test]
fn the_saved_dimming_does_not_replace_the_brightness_of_the_desk(cx: &mut TestAppContext) {
    let mut settings = settings_with_desk();
    settings.dimming = settings_with_dimming().dimming;
    settings.applies_desk_at_start = true;
    let mut fixture = Fixture::with_readings(settings, Vec::new(), cx);
    fixture.mac.state.borrow_mut().displays[2]
        .placement
        .origin
        .y += 1;
    fixture.update(|desktop, cx| desktop.read_displays(cx));
    fixture.update(Desktop::apply_desk_at_start);
    assert!(fixture.has_trial());
    // The first reading arrives during the question.
    fixture.read(BrightnessMethod::Image, 1.);
    fixture.update(Desktop::keep);
    let levels = [(key(RIGHT), 0.25), (key(RIGHT), 0.3)];
    assert_eq!(fixture.brightness_levels(), levels);
}

/// Presses the shortcuts for the brightness of the left display.
fn press(fixture: &mut Fixture<'_>, steps: &[f32]) {
    for step in steps {
        fixture.update(|desktop, cx| desktop.step_brightness(&key(LEFT), *step, cx));
    }
}

/// Returns fresh readings with a brightness of the left display.
fn readings_with(level: Option<f32>) -> Vec<Reading> {
    let mut readings = fixtures::readings();
    readings[0].level = level;
    readings
}

#[gpui_kit::test]
fn a_step_after_a_pause_starts_from_the_real_value(cx: &mut TestAppContext) {
    use brightness::Command::{Change, Measure};
    let mut fixture = Fixture::new(Settings::default(), cx);
    fixture.advance(FRESH_TIME);
    press(&mut fixture, &[0.125, 0.125, 0.125]);
    assert_eq!(fixture.mac.commands(), [Measure], "one reading is enough");
    // The user changed the brightness with the buttons on the display.
    fixture
        .readings
        .unbounded_send(readings_with(Some(0.25)))
        .unwrap();
    fixture.cx.run_until_parked();
    let change = |level| {
        Change(DisplayBrightness {
            key: key(LEFT),
            level,
        })
    };
    assert_eq!(fixture.mac.commands(), [change(0.625)]);
    // The value is known now.
    press(&mut fixture, &[-0.125]);
    assert_eq!(fixture.mac.commands(), [change(0.5)]);
    // Each request also is a known value.
    for level in [0.375, 0.25] {
        fixture.advance(FRESH_TIME / 2);
        press(&mut fixture, &[-0.125]);
        assert_eq!(fixture.mac.commands(), [change(level)]);
    }
}

#[gpui_kit::test]
fn each_step_stays_in_the_range(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(Settings::default(), cx);
    fixture.advance(FRESH_TIME);
    press(&mut fixture, &[0.5, 0.5, -0.25]);
    fixture
        .readings
        .unbounded_send(readings_with(Some(0.75)))
        .unwrap();
    fixture.cx.run_until_parked();
    assert_eq!(fixture.brightness_levels(), [(key(LEFT), 0.75)]);
}

#[gpui_kit::test]
fn a_display_without_an_answer_gets_no_step(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(Settings::default(), cx);
    // The display does not answer, or it is not connected any more.
    for readings in [readings_with(None), Vec::new()] {
        fixture.advance(FRESH_TIME);
        press(&mut fixture, &[0.125]);
        fixture.readings.unbounded_send(readings).unwrap();
        fixture.cx.run_until_parked();
        fixture
            .readings
            .unbounded_send(readings_with(Some(0.25)))
            .unwrap();
        fixture.cx.run_until_parked();
        assert_eq!(fixture.brightness_levels(), []);
    }
}

#[gpui_kit::test]
fn a_choice_during_the_reading_replaces_the_steps(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(Settings::default(), cx);
    fixture.advance(FRESH_TIME);
    press(&mut fixture, &[0.125]);
    fixture.update(|desktop, cx| desktop.set_brightness(&key(LEFT), 0.5, cx));
    fixture
        .readings
        .unbounded_send(readings_with(Some(0.25)))
        .unwrap();
    fixture.cx.run_until_parked();
    assert_eq!(fixture.brightness_levels(), [(key(LEFT), 0.5)]);
}

/// Returns settings with a saved dimming of the left and the right display.
fn settings_with_dimming() -> Settings {
    let level = |level| DimmedLevel::new(level).unwrap();
    Settings {
        dimming: [(key(LEFT), level(0.5)), (key(RIGHT), level(0.25))].into(),
        ..Settings::default()
    }
}

/// Starts the app on a Mac whose right image is not dark.
fn start_with_dimming(cx: &mut TestAppContext) -> Fixture<'_> {
    let mut readings = fixtures::readings();
    readings[1].level = Some(1.);
    Fixture::with_readings(settings_with_dimming(), readings, cx)
}

#[gpui_kit::test]
fn the_app_darkens_an_image_again_after_a_start(cx: &mut TestAppContext) {
    let mut fixture = start_with_dimming(cx);
    // The left display accepts commands, so it keeps its brightness itself.
    assert_eq!(fixture.brightness_levels(), [(key(RIGHT), 0.25)]);
    fixture.advance(SAVE_DELAY);
    assert_eq!(fixture.saved_dimming(), [(key(RIGHT), 0.25)]);

    // A later reading does not replace the choice of the user.
    fixture.update(|desktop, cx| desktop.set_brightness(&key(RIGHT), 1., cx));
    fixture.mac.commands();
    let mut readings = fixtures::readings();
    readings[1].level = Some(1.);
    fixture.readings.unbounded_send(readings).unwrap();
    fixture.cx.run_until_parked();
    assert_eq!(fixture.brightness_levels(), []);
    fixture.advance(SAVE_DELAY);
    assert_eq!(fixture.saved_dimming(), []);
}

#[gpui_kit::test]
fn a_rejected_dimming_starts_again(cx: &mut TestAppContext) {
    use brightness::Command::{Change, Check, Read, Restore};
    let mut fixture = start_with_dimming(cx);
    let saved = [(key(RIGHT), 0.25)];
    let dimming = [Change(DisplayBrightness {
        key: key(RIGHT),
        level: 0.25,
    })];
    assert_eq!(fixture.mac.commands(), dimming);
    let mut rejection = fixtures::readings();
    rejection[1].level = Some(1.);
    rejection[1].last_change = LastChange::Rejected;
    for _ in 0..2 {
        fixture.readings.unbounded_send(rejection.clone()).unwrap();
        fixture.advance(SAVE_DELAY);
        assert_eq!(fixture.saved_dimming(), saved);
        assert_eq!(fixture.mac.commands(), [], "the attempts have a pause");
        // An attempt can cause the report about the profiles.
        fixture.update(|desktop, _| desktop.check_images());
        assert_eq!(fixture.mac.commands(), [Check]);

        // The method can be another one now, so the attempt needs a reading.
        fixture.update(|desktop, _| desktop.restore_images());
        assert_eq!(fixture.mac.commands(), [Restore, Read]);
        fixture.read(BrightnessMethod::Image, 1.);
        assert_eq!(fixture.mac.commands(), dimming);
    }
    fixture.read(BrightnessMethod::Image, 0.25);
    fixture.advance(SAVE_DELAY);
    assert_eq!(fixture.saved_dimming(), saved);
    fixture.update(|desktop, _| desktop.restore_images());
    assert_eq!(fixture.mac.commands(), [Restore]);
}

#[gpui_kit::test]
fn a_rejected_choice_replaces_the_saved_dimming(cx: &mut TestAppContext) {
    let mut rejection = fixtures::readings();
    rejection[1].level = Some(1.);
    rejection[1].last_change = LastChange::Rejected;
    for (choice, dimming) in [(0.6, vec![(key(RIGHT), 0.6)]), (1., vec![])] {
        let mut fixture = start_with_dimming(cx);
        fixture.readings.unbounded_send(rejection.clone()).unwrap();
        fixture.advance(SAVE_DELAY);
        assert_eq!(fixture.saved_dimming(), [(key(RIGHT), 0.25)]);

        fixture.update(|desktop, cx| desktop.set_brightness(&key(RIGHT), choice, cx));
        fixture.mac.commands();
        fixture.readings.unbounded_send(rejection.clone()).unwrap();
        fixture.advance(SAVE_DELAY);
        assert_eq!(fixture.saved_dimming(), dimming);
        // The next reading starts an attempt with the choice of the user.
        fixture.read(BrightnessMethod::Image, 1.);
        assert_eq!(fixture.brightness_levels(), dimming);
    }
}

#[gpui_kit::test]
fn a_request_before_the_first_reading_replaces_the_saved_dimming(cx: &mut TestAppContext) {
    let mut fixture = Fixture::with_readings(settings_with_dimming(), Vec::new(), cx);
    fixture.update(|desktop, cx| desktop.set_brightness(&key(RIGHT), 0.75, cx));
    fixture.mac.commands();
    fixture.read(BrightnessMethod::Image, 0.75);
    assert_eq!(fixture.brightness_levels(), []);
    fixture.advance(SAVE_DELAY);
    assert_eq!(fixture.saved_dimming(), [(key(RIGHT), 0.75)]);
}

#[gpui_kit::test]
fn the_app_saves_only_the_dimming_by_software(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(Settings::default(), cx);
    for level in [0.6, 0.5, 0.4] {
        fixture.update(|desktop, cx| {
            desktop.set_brightness(&key(LEFT), level, cx);
            desktop.set_brightness(&key(RIGHT), level, cx);
        });
        assert_eq!(fixture.saved_dimming(), [], "the slider still moves");
        fixture.advance(SAVE_DELAY / 2);
    }
    fixture.advance(SAVE_DELAY);
    assert_eq!(fixture.saved_dimming(), [(key(RIGHT), 0.4)]);

    // The display accepts commands now, so the app ends the dimming.
    fixture.read(BrightnessMethod::Command, 0.8);
    fixture.advance(SAVE_DELAY);
    assert_eq!(fixture.saved_dimming(), []);
}

#[gpui_kit::test]
fn a_disconnected_display_keeps_its_saved_dimming(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(Settings::default(), cx);
    fixture.update(|desktop, cx| desktop.set_brightness(&key(RIGHT), 0.4, cx));
    fixture.advance(SAVE_DELAY);
    fixture.readings.unbounded_send(Vec::new()).unwrap();
    fixture.advance(SAVE_DELAY * 2);
    assert_eq!(fixture.saved_dimming(), [(key(RIGHT), 0.4)]);
}

#[gpui_kit::test]
fn the_end_of_the_app_saves_the_last_dimming(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(Settings::default(), cx);
    fixture.update(|desktop, cx| desktop.set_brightness(&key(RIGHT), 0.4, cx));
    fixture.cx.update(|cx| cx.shutdown());
    assert_eq!(fixture.saved_dimming(), [(key(RIGHT), 0.4)]);
}
