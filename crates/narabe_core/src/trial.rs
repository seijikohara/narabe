//! The time in which the user tests a new arrangement.

use std::time::{Duration, Instant};

use crate::{Display, Layout};

/// The time in which the user must confirm a change.
pub const TRIAL_TIME: Duration = Duration::from_secs(15);
/// The number of attempts to restore the earlier arrangement, one in each second.
/// macOS can reject an arrangement for a short time, for example while a display
/// connects. A display can be dark in this time, so the number is small.
pub const RESTORE_ATTEMPTS: u32 = 5;

/// A new arrangement that the user has not confirmed yet.
///
/// The value decides what happens next, and the app calls macOS. The trial ends
/// only with [`Action::End`] or when the user keeps the arrangement. No failure
/// ends it, so a way back always remains.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trial {
    before: Layout,
    phase: Phase,
}

/// A part of a trial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The app asks whether the user wants to keep the arrangement.
    Asking {
        /// The time at which the app restores the earlier arrangement.
        deadline: Instant,
    },
    /// The app tries to restore the earlier arrangement in each second.
    Restoring {
        /// The number of attempts that macOS rejected.
        failures: u32,
    },
    /// No display is connected. The app restores the earlier arrangement when one
    /// appears.
    Waiting,
    /// macOS rejected all attempts. The app tries again when the user asks for it
    /// and when macOS reports a change.
    Failed,
}

/// What the app must do for a trial.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Apply this arrangement, and pass the result to [`Trial::on_result`].
    Restore {
        /// The earlier arrangement of the connected displays.
        layout: Layout,
        /// Whether exactly the displays of the earlier arrangement are connected.
        is_complete: bool,
    },
    /// Restore the permanent arrangement of macOS, and pass the displays to
    /// [`Trial::on_permanent`].
    RestorePermanent,
    /// Wait for the next event.
    Wait,
    /// Discard the trial. No connected display has an arrangement without a
    /// confirmation.
    End,
}

impl Trial {
    /// Starts a trial. `before` is the arrangement that the user confirmed last.
    pub fn new(before: Layout, now: Instant) -> Self {
        Self {
            before,
            phase: Phase::asking(now),
        }
    }

    /// Returns the arrangement that the user confirmed last.
    pub const fn before(&self) -> &Layout {
        &self.before
    }

    /// Returns the current part of the trial.
    pub const fn phase(&self) -> Phase {
        self.phase
    }

    /// Returns the time for the answer in seconds, rounded up.
    pub fn seconds_left(&self, now: Instant) -> u64 {
        match self.phase {
            Phase::Asking { deadline } => {
                let time = deadline.saturating_duration_since(now);
                time.as_secs_f64().ceil() as u64
            }
            Phase::Restoring { .. } | Phase::Waiting | Phase::Failed => 0,
        }
    }

    /// Asks again after another change. The arrangement that the user confirmed
    /// last stays the same.
    pub fn ask_again(&mut self, now: Instant) {
        self.phase = Phase::asking(now);
    }

    /// Ends the question. Call [`Self::restore`] next.
    pub const fn revert(&mut self) {
        self.phase = Phase::Restoring { failures: 0 };
    }

    /// Continues the trial. The app calls the function in each second.
    ///
    /// Returns whether the app must call [`Self::restore`] now.
    pub fn tick(&mut self, now: Instant) -> bool {
        match self.phase {
            Phase::Asking { deadline } if now < deadline => false,
            Phase::Asking { .. } => {
                self.revert();
                true
            }
            Phase::Restoring { .. } => true,
            Phase::Waiting | Phase::Failed => false,
        }
    }

    /// Continues the trial after macOS reported a change.
    ///
    /// Returns whether the app must call [`Self::restore`] now.
    pub fn on_report(&mut self, has_other_displays: bool) -> bool {
        match self.phase {
            // The dark display can be the one that the user disconnected. An answer
            // would also belong to other displays than the question.
            _ if has_other_displays => {
                self.revert();
                true
            }
            Phase::Waiting => {
                self.revert();
                true
            }
            Phase::Failed => true,
            Phase::Asking { .. } | Phase::Restoring { .. } => false,
        }
    }

    /// Returns the next step to the earlier arrangement.
    pub fn restore(&mut self, displays: &[Display]) -> Action {
        if displays.is_empty() {
            self.phase = Phase::Waiting;
            return Action::Wait;
        }
        let layout = self.before.for_displays(displays);
        // macOS can restore the arrangement itself after the last attempt.
        let is_back = self.phase == Phase::Failed && layout.is_current(displays);
        // The trial did not change a display that connected later.
        let has_only_other_displays = layout.placements.is_empty();
        if is_back || has_only_other_displays {
            return Action::End;
        }
        Action::Restore {
            layout,
            is_complete: self.before.matches(displays),
        }
    }

    /// Continues the trial after the attempt of [`Action::Restore`].
    pub fn on_result(&mut self, is_accepted: bool) -> Action {
        if is_accepted {
            return Action::End;
        }
        let Phase::Restoring { failures } = self.phase else {
            return Action::Wait;
        };
        let failures = failures + 1;
        if failures < RESTORE_ATTEMPTS {
            self.phase = Phase::Restoring { failures };
            return Action::Wait;
        }
        self.phase = Phase::Failed;
        Action::RestorePermanent
    }

    /// Continues the trial after [`Action::RestorePermanent`]. macOS reports no
    /// result, so the function compares the displays.
    pub fn on_permanent(&mut self, displays: &[Display]) -> Action {
        match self.restore(displays) {
            Action::Restore { .. } => Action::Wait,
            action => action,
        }
    }
}

impl Phase {
    fn asking(now: Instant) -> Self {
        Self::Asking {
            deadline: now + TRIAL_TIME,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Point,
        display::tests::{display, mode, size},
    };

    const SECOND: Duration = Duration::from_secs(1);
    const FAILED_ONCE: Phase = Phase::Restoring { failures: 1 };
    const RESTORING: Phase = Phase::Restoring { failures: 0 };

    /// The first display is the main display.
    fn displays() -> [Display; 2] {
        let modes = || vec![mode(size(1000, 600, 2), 60), mode(size(2000, 1200, 2), 60)];
        [display("A", modes(), 0, 0), display("B", modes(), 1000, 0)]
    }

    /// Returns the displays with an arrangement that the user has not confirmed.
    fn changed() -> [Display; 2] {
        let mut displays = displays();
        displays[0].placement.mode = displays[0].modes[1].key;
        displays[1].placement.origin.x = 2000;
        displays
    }

    fn trial(phase: Phase) -> Trial {
        Trial {
            before: Layout::of(&displays()),
            phase,
        }
    }

    fn restore(displays: &[Display], is_complete: bool) -> Action {
        Action::Restore {
            layout: Layout::of(displays),
            is_complete,
        }
    }

    #[test]
    fn the_question_ends_with_its_time() {
        let start = Instant::now();
        let mut trial = Trial::new(Layout::of(&displays()), start);
        assert_eq!(trial.seconds_left(start), 15);
        assert_eq!(trial.seconds_left(start + SECOND / 2), 15);
        assert_eq!(trial.seconds_left(start + SECOND), 14);
        assert!(!trial.tick(start + SECOND * 14));
        // Another change starts the time again, and the earlier arrangement stays.
        trial.ask_again(start + SECOND * 14);
        assert_eq!(trial.before(), &Layout::of(&displays()));
        assert!(!trial.tick(start + SECOND * 28));
        assert!(trial.tick(start + SECOND * 29));
        assert_eq!(trial.phase(), RESTORING);
        assert_eq!(trial.seconds_left(start), 0);
    }

    #[test]
    fn each_phase_reacts_to_the_time() {
        let now = Instant::now();
        let deadline = now + SECOND;
        for (phase, has_to_restore) in [
            (Phase::Asking { deadline }, false),
            (Phase::Asking { deadline: now }, true),
            (RESTORING, true),
            (FAILED_ONCE, true),
            (Phase::Waiting, false),
            (Phase::Failed, false),
        ] {
            assert_eq!(trial(phase).tick(now), has_to_restore, "{phase:?}");
        }
    }

    #[test]
    fn each_phase_reacts_to_a_report_of_macos() {
        let deadline = Instant::now();
        let asking = Phase::Asking { deadline };
        for (phase, has_to_restore, next) in [
            (asking, false, asking),
            (FAILED_ONCE, false, FAILED_ONCE),
            (Phase::Waiting, true, RESTORING),
            (Phase::Failed, true, Phase::Failed),
        ] {
            let mut same_displays = trial(phase);
            assert_eq!(same_displays.on_report(false), has_to_restore, "{phase:?}");
            assert_eq!(same_displays.phase(), next);
            let mut other_displays = trial(phase);
            assert!(other_displays.on_report(true), "{phase:?}");
            assert_eq!(other_displays.phase(), RESTORING);
        }
    }

    #[test]
    fn the_connected_displays_get_the_earlier_arrangement() {
        let [first, second] = displays();
        let [_, changed_second] = changed();
        let mut trial = trial(RESTORING);
        assert_eq!(trial.restore(&changed()), restore(&displays(), true));
        // The main display is missing, so the other one becomes the main display.
        let mut alone = second.clone();
        alone.placement.origin = Point::default();
        assert_eq!(
            trial.restore(std::slice::from_ref(&changed_second)),
            restore(&[alone], false)
        );
        // The trial did not change the third display.
        let third = display("C", first.modes.clone(), 3000, 0);
        let displays = [first, second, third.clone()];
        assert_eq!(trial.restore(&displays), restore(&displays[..2], false));
        assert_eq!(trial.restore(&[third]), Action::End);
    }

    #[test]
    fn a_trial_waits_until_a_display_appears() {
        for phase in [RESTORING, FAILED_ONCE, Phase::Failed] {
            let mut trial = trial(phase);
            assert_eq!(trial.restore(&[]), Action::Wait);
            assert_eq!(trial.phase(), Phase::Waiting);
            assert!(trial.on_report(false));
            assert_eq!(trial.restore(&changed()), restore(&displays(), true));
        }
    }

    #[test]
    fn an_accepted_arrangement_ends_the_trial() {
        for phase in [RESTORING, FAILED_ONCE, Phase::Failed] {
            assert_eq!(trial(phase).on_result(true), Action::End);
        }
    }

    #[test]
    fn a_rejected_arrangement_never_ends_the_trial() {
        let mut trial = trial(RESTORING);
        for failures in 1..RESTORE_ATTEMPTS {
            assert_eq!(trial.on_result(false), Action::Wait);
            assert_eq!(trial.phase(), Phase::Restoring { failures });
        }
        assert_eq!(trial.on_result(false), Action::RestorePermanent);
        assert_eq!(trial.phase(), Phase::Failed);
        // Another report permits one attempt, and the user permits all of them.
        assert_eq!(trial.on_result(false), Action::Wait);
        assert_eq!(trial.phase(), Phase::Failed);
        trial.revert();
        assert_eq!(trial.on_result(false), Action::Wait);
        assert_eq!(trial.phase(), FAILED_ONCE);
    }

    #[test]
    fn the_displays_show_whether_macos_restored_its_arrangement() {
        assert_eq!(trial(Phase::Failed).on_permanent(&displays()), Action::End);
        let mut trial = trial(Phase::Failed);
        assert_eq!(trial.on_permanent(&changed()), Action::Wait);
        assert_eq!(trial.phase(), Phase::Failed);
        // macOS can need more time than the call. A later report then ends the trial.
        assert!(trial.on_report(false));
        assert_eq!(trial.restore(&displays()), Action::End);
        // An empty list says nothing about the arrangement.
        assert_eq!(trial.on_permanent(&[]), Action::Wait);
        assert_eq!(trial.phase(), Phase::Waiting);
    }
}
