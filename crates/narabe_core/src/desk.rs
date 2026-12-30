//! Saved arrangements.

use serde::{Deserialize, Serialize};

use crate::{Display, DisplayKey, Layout};

/// An arrangement that the user saved, for example for the office.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Desk {
    /// Identifies the desk. The number never changes.
    pub id: u32,
    /// The name that the user entered.
    pub name: String,
    /// The modes and the positions of the displays.
    pub layout: Layout,
    /// The brightness of the displays. The app restores the values together with
    /// the arrangement.
    pub brightness: Vec<DisplayBrightness>,
    /// Whether the app applies the desk when exactly these displays are
    /// connected.
    pub is_automatic: bool,
    /// The keyboard shortcut in the format of `narabe_macos::Shortcut`.
    pub shortcut: Option<String>,
}

/// The brightness of a display in a desk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DisplayBrightness {
    /// The display.
    pub key: DisplayKey,
    /// The brightness from 0 to 1.
    pub level: f32,
}

impl Desk {
    /// Returns whether exactly the displays of the desk are connected.
    pub fn matches(&self, displays: &[Display]) -> bool {
        self.layout.matches(displays)
    }

    /// Returns the arrangement for the connected displays.
    ///
    /// A display can lose a mode, for example with another cable. Such a display
    /// gets the same size with another refresh rate if possible. Otherwise it
    /// keeps its current mode, and the function repairs the positions. Returns
    /// `None` if [`Self::matches`] is false.
    pub fn layout_for(&self, displays: &[Display]) -> Option<Layout> {
        if !self.matches(displays) {
            return None;
        }
        let mut layout = self.layout.for_displays(displays);
        for display in displays {
            let saved = layout.placement(&display.key)?.mode;
            if !display.modes.iter().any(|mode| mode.key == saved) {
                let mode = display.mode_with_size(saved.size);
                layout.set_mode(&display.key, mode.unwrap_or(display.placement.mode));
            }
        }
        // The file of the desks can contain an arrangement that breaks the rules.
        layout.repair();
        Some(layout)
    }
}

/// Returns the automatic desk for the connected displays. If more than one desk
/// matches, the function returns the last one.
pub fn desk_for<'a>(desks: &'a [Desk], displays: &[Display]) -> Option<&'a Desk> {
    desks
        .iter()
        .rfind(|desk| desk.is_automatic && desk.matches(displays))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Mode, Point,
        display::tests::{display, mode, size},
    };

    fn desk(id: u32, displays: &[Display]) -> Desk {
        Desk {
            id,
            name: "Office".to_owned(),
            layout: Layout::of(displays),
            brightness: Vec::new(),
            is_automatic: true,
            shortcut: None,
        }
    }

    fn small() -> Mode {
        mode(size(1000, 600, 2), 60)
    }

    fn large() -> Mode {
        mode(size(2000, 1200, 2), 60)
    }

    /// The first display is on the left of the second display.
    fn displays() -> [Display; 2] {
        [
            display("A", vec![large(), small()], 0, 0),
            display("B", vec![small(), large()], 2000, 0),
        ]
    }

    #[test]
    fn a_desk_matches_exactly_its_displays() {
        let [first, second] = displays();
        let third = display("C", vec![small()], 3000, 0);
        let desk = desk(1, &[first.clone(), second.clone()]);
        assert!(desk.matches(&[second.clone(), first.clone()]));
        assert!(!desk.matches(std::slice::from_ref(&first)));
        assert!(!desk.matches(&[first.clone(), third.clone()]));
        assert!(!desk.matches(&[first, second, third]));
    }

    #[test]
    fn a_desk_restores_the_arrangement() {
        let saved = displays();
        let desk = desk(1, &saved);
        let [mut first, mut second] = saved.clone();
        first.placement.origin = Point { x: 1000, y: 0 };
        first.placement.mode = small().key;
        second.placement.origin = Point::default();
        // The result has the order of the connected displays.
        let layout = desk.layout_for(&[second, first.clone()]).unwrap();
        let [saved_first, saved_second] = saved.map(|display| display.placement);
        assert_eq!(layout.placements, [saved_second, saved_first]);
        assert_eq!(desk.layout_for(&[first]), None);
    }

    #[test]
    fn a_display_without_its_mode_gets_a_similar_mode() {
        let saved = displays();
        let desk = desk(1, &saved);
        let [mut first, second] = saved;
        first.modes = vec![mode(large().key.size, 50), mode(large().key.size, 30)];
        let layout = desk.layout_for(&[first.clone(), second.clone()]).unwrap();
        assert_eq!(layout.placements[0].mode, first.modes[0].key);
        assert_eq!(layout.placements[1], second.placement);
        // The display lost the size. The other display closes the gap.
        first.modes = vec![small()];
        first.placement.mode = small().key;
        let layout = desk.layout_for(&[first, second]).unwrap();
        assert_eq!(layout.placements[0].mode, small().key);
        assert_eq!(layout.placements[1].origin, Point { x: 1000, y: 0 });
    }

    #[test]
    fn the_last_automatic_desk_applies() {
        let displays = displays();
        let desks = [
            desk(1, &displays),
            desk(2, &displays),
            Desk {
                is_automatic: false,
                ..desk(3, &displays)
            },
            desk(4, &displays[..1]),
        ];
        assert_eq!(desk_for(&desks, &displays).map(|desk| desk.id), Some(2));
        assert_eq!(desk_for(&desks[2..], &displays), None);
    }
}
