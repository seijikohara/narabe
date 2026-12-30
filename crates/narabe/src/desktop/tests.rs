//! Tests of the trial and of the desks on a fake Mac.

use std::{cell::RefCell, rc::Rc};

use futures_channel::mpsc::UnboundedSender;
use gpui::TestAppContext;
use narabe_core::{GAP_TIME, MAXIMUM_REPETITIONS, RESTORE_ATTEMPTS, TRIAL_TIME};

use super::*;
use crate::{
    brightness,
    fixtures::{self, BUILT_IN, FakeMac, LEFT, RIGHT, key},
};

/// The app on a fake Mac.
struct Fixture<'a> {
    mac: FakeMac,
    desktop: Entity<Desktop>,
    notices: Rc<RefCell<Vec<Notice>>>,
    cx: &'a mut TestAppContext,
    _readings: UnboundedSender<Vec<Reading>>,
}

impl<'a> Fixture<'a> {
    fn new(settings: Settings, cx: &'a mut TestAppContext) -> Self {
        let mac = FakeMac::new(fixtures::displays());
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
        readings.unbounded_send(fixtures::readings()).unwrap();
        cx.run_until_parked();
        mac.commands();
        Self {
            mac,
            desktop,
            notices,
            cx,
            _readings: readings,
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
        let commands = self.mac.commands().into_iter();
        commands
            .filter(|command| matches!(command, brightness::Command::Change(_)))
            .count()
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

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
fn a_rejected_second_change_restores_the_arrangement(cx: &mut TestAppContext) {
    let (mut fixture, before, after) = Fixture::with_trial(cx);
    let mut layout = after;
    layout.set_main(&key(BUILT_IN));
    fixture.mac.state.borrow_mut().rejected = Some(layout.clone());
    fixture.update(|desktop, cx| desktop.change(layout, cx));
    assert_eq!(fixture.requests(), [(before, Lifetime::Permanent)]);
    assert!(!fixture.has_trial());
}

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
fn a_desk_for_other_displays_does_not_end_the_trial(cx: &mut TestAppContext) {
    let (mut fixture, _, after) = Fixture::with_trial(cx);
    let mut desk = fixtures::desks().remove(1);
    desk.layout.placements.pop();
    assert!(!fixture.update(|desktop, cx| desktop.apply_desk(&desk, cx)));
    assert!(fixture.has_trial());
    assert_eq!(fixture.layout(), after);
}

#[gpui::test]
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

#[gpui::test]
fn a_rejected_confirmation_restores_the_arrangement(cx: &mut TestAppContext) {
    let (mut fixture, before, after) = Fixture::with_trial(cx);
    fixture.mac.state.borrow_mut().rejected = Some(after);
    fixture.update(Desktop::keep);
    assert_eq!(fixture.requests(), [(before, Lifetime::Permanent)]);
    assert!(!fixture.has_trial());
    assert_eq!(fixture.failures().len(), 1);
}

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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

#[gpui::test]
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
