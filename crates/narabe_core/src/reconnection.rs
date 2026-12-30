//! Displays that disconnect and connect again.

use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

use crate::{Display, DisplayKey, Layout};

/// The longest gap that does not count as a new connection. A display needs some
/// seconds to connect again after a sleep or after a change of its mode.
pub const GAP_TIME: Duration = Duration::from_secs(10);
/// The time in which the app counts how often it arranged the same displays. A
/// display that cannot show its mode disconnects and returns within seconds.
pub const REPETITION_TIME: Duration = Duration::from_secs(60);
/// The number of automatic arrangements in this time. Then, the app stops.
pub const MAXIMUM_REPETITIONS: usize = 3;

/// The displays that disconnected, and the automatic arrangements.
#[derive(Clone, Debug, Default)]
pub struct Reconnections {
    departures: Vec<Departure>,
    arrangements: Vec<(BTreeSet<DisplayKey>, Instant)>,
}

/// An arrangement whose displays are not connected together any more.
#[derive(Clone, Debug)]
struct Departure {
    layout: Layout,
    time: Instant,
    has_trial: bool,
}

/// The arrangement of displays before they disconnected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earlier {
    /// The arrangement that the user confirmed last.
    pub layout: Layout,
    /// Whether the displays returned within [`GAP_TIME`].
    pub is_recent: bool,
}

impl Reconnections {
    /// Remembers an arrangement when other displays connect or disconnect.
    /// `layout` is the arrangement that the user confirmed last.
    ///
    /// `has_trial` means that the displays had another arrangement at that time.
    /// macOS could show it again when the displays return, so the app remembers
    /// `layout` until then.
    pub fn remember(&mut self, layout: Layout, has_trial: bool, now: Instant) {
        if layout.placements.is_empty() {
            return;
        }
        self.departures.retain(|departure| {
            departure.layout.keys() != layout.keys()
                && (departure.has_trial || departure.is_recent(now))
        });
        self.departures.push(Departure {
            layout,
            time: now,
            has_trial,
        });
    }

    /// Returns the arrangement that the connected displays had before a short gap
    /// or before the end of a trial. The function forgets the arrangement.
    pub fn take(&mut self, displays: &[Display], now: Instant) -> Option<Earlier> {
        let index = self
            .departures
            .iter()
            .position(|departure| departure.layout.matches(displays))?;
        let departure = self.departures.remove(index);
        let is_recent = departure.is_recent(now);
        (is_recent || departure.has_trial).then_some(Earlier {
            layout: departure.layout,
            is_recent,
        })
    }

    /// Counts an automatic arrangement of the connected displays, and returns
    /// whether the app can continue with it.
    ///
    /// A call counts even if the function does not permit the arrangement. The app
    /// therefore does not continue while the displays return often.
    pub fn permits(&mut self, displays: &[Display], now: Instant) -> bool {
        let layout = Layout::of(displays);
        let keys: BTreeSet<_> = layout.keys().into_iter().cloned().collect();
        self.arrangements
            .retain(|(_, time)| now.saturating_duration_since(*time) < REPETITION_TIME);
        let same = self.arrangements.iter().filter(|(other, _)| *other == keys);
        let is_permitted = same.count() < MAXIMUM_REPETITIONS;
        self.arrangements.push((keys, now));
        is_permitted
    }
}

impl Departure {
    fn is_recent(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.time) <= GAP_TIME
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::tests::{display, mode, size};

    const SECOND: Duration = Duration::from_secs(1);

    /// The displays have the names of the letters.
    fn displays(names: &str) -> Vec<Display> {
        let modes = vec![mode(size(1000, 600, 2), 60)];
        names
            .split("")
            .filter(|name| !name.is_empty())
            .zip(0..)
            .map(|(name, index)| display(name, modes.clone(), index * 1000, 0))
            .collect()
    }

    fn layout(names: &str) -> Layout {
        Layout::of(&displays(names))
    }

    #[test]
    fn displays_get_their_arrangement_after_a_short_gap() {
        let start = Instant::now();
        let mut reconnections = Reconnections::default();
        for (gap, is_recent) in [
            (Duration::ZERO, true),
            (GAP_TIME, true),
            (GAP_TIME + SECOND, false),
        ] {
            reconnections.remember(layout("AB"), false, start);
            assert_eq!(reconnections.take(&displays("A"), start), None);
            // macOS can report the displays in another order.
            let earlier = reconnections.take(&displays("BA"), start + gap);
            let expected = Earlier {
                layout: layout("AB"),
                is_recent: true,
            };
            assert_eq!(earlier, is_recent.then_some(expected), "{gap:?}");
            assert_eq!(reconnections.take(&displays("AB"), start), None);
        }
    }

    #[test]
    fn displays_can_return_one_after_the_other() {
        let start = Instant::now();
        let mut reconnections = Reconnections::default();
        for (names, second) in [("ABC", 0), ("A", 2), ("AB", 4)] {
            let now = start + SECOND * second;
            reconnections.remember(layout(names), false, now);
        }
        let earlier = reconnections.take(&displays("ABC"), start + SECOND * 6);
        assert_eq!(earlier.map(|earlier| earlier.layout), Some(layout("ABC")));
    }

    #[test]
    fn the_arrangement_before_a_trial_stays_known() {
        let start = Instant::now();
        let later = start + GAP_TIME * 100;
        let mut reconnections = Reconnections::default();
        reconnections.remember(layout("AB"), true, start);
        reconnections.remember(layout("A"), false, start);
        reconnections.remember(layout("C"), false, later);
        assert_eq!(reconnections.departures.len(), 2, "the app forgot A");
        assert_eq!(
            reconnections.take(&displays("AB"), later),
            Some(Earlier {
                layout: layout("AB"),
                is_recent: false
            })
        );
    }

    #[test]
    fn a_new_departure_replaces_the_one_of_the_same_displays() {
        let start = Instant::now();
        let mut reconnections = Reconnections::default();
        reconnections.remember(layout("AB"), true, start);
        reconnections.remember(layout("BA"), false, start);
        let earlier = reconnections.take(&displays("AB"), start);
        assert_eq!(earlier.map(|earlier| earlier.layout), Some(layout("BA")));
        assert_eq!(reconnections.take(&displays("AB"), start), None);
    }

    #[test]
    fn the_app_stops_after_three_arrangements() {
        let start = Instant::now();
        let mut reconnections = Reconnections::default();
        let mut permits = |names, second| {
            let now = start + SECOND * second;
            reconnections.permits(&displays(names), now)
        };
        assert!(permits("AB", 0));
        assert!(permits("BA", 5));
        assert!(permits("AB", 10));
        assert!(!permits("AB", 15));
        assert!(permits("A", 15), "other displays have their own number");
        // The last call counts too.
        assert!(!permits("AB", 61));
        assert!(permits("AB", 75));
    }
}
