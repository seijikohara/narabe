//! The sizes of the desktop that a user can select.

use std::cmp::Reverse;

use crate::{DesktopSize, Display, DisplayKey, ModeKey};

/// The largest relative difference between the aspect ratios of the panel and of
/// a size that fills it. A size has whole points, so the ratios are seldom equal.
/// The value separates panels with the ratios 21:9 (2560 × 1080) and 43:18
/// (3440 × 1440).
const ASPECT_RATIO_TOLERANCE: f64 = 0.005;

/// Selects how many sizes of the desktop the app offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeRange {
    /// The sizes that fill the panel without distortion, one variant for each
    /// width. The variant with the most pixels is the sharpest one.
    Recommended,
    /// Each size and each variant that macOS offers.
    All,
}

impl Display {
    /// Returns the sizes of the desktop, the largest text first.
    ///
    /// The result contains the current size in both ranges, so a control can
    /// always show it.
    pub fn sizes(&self, range: SizeRange) -> Vec<DesktopSize> {
        let mut sizes = match range {
            SizeRange::Recommended => self.recommended_sizes(),
            SizeRange::All => self.modes.iter().map(|mode| mode.key.size).collect(),
        };
        sizes.push(self.placement.mode.size);
        sizes.sort_unstable_by_key(|size| (size.width, size.height, Reverse(pixels(*size))));
        sizes.dedup();
        sizes
    }

    /// Returns the sizes that fill the panel, the largest text first.
    fn recommended_sizes(&self) -> Vec<DesktopSize> {
        let panel = self.panel_aspect_ratio();
        let fills_panel = |size: &DesktopSize| {
            panel.is_none_or(|panel| {
                let ratio = f64::from(size.width) / f64::from(size.height);
                (ratio / panel - 1.).abs() <= ASPECT_RATIO_TOLERANCE
            })
        };
        let mut sizes: Vec<_> = self
            .modes
            .iter()
            .map(|mode| mode.key.size)
            .filter(fills_panel)
            .collect();
        sizes.sort_unstable_by_key(|size| (size.width, Reverse(pixels(*size))));
        sizes.dedup_by_key(|size| size.width);
        sizes
    }

    /// Returns the width of the panel divided by its height.
    pub(crate) fn panel_aspect_ratio(&self) -> Option<f64> {
        self.modes
            .iter()
            .filter(|mode| mode.is_native)
            .map(|mode| mode.key.size)
            .max_by_key(|size| pixels(*size))
            .map(|size| f64::from(size.pixel_width) / f64::from(size.pixel_height))
    }

    /// Returns the recommended size with the next larger or smaller text.
    ///
    /// Returns `None` at the end of the list.
    pub fn next_size(&self, has_larger_text: bool) -> Option<DesktopSize> {
        let current = self.placement.mode.size.width;
        let mut sizes = self.recommended_sizes().into_iter();
        if has_larger_text {
            sizes.rfind(|size| size.width < current)
        } else {
            sizes.find(|size| size.width > current)
        }
    }
}

/// Returns the number of pixels that the Mac draws.
fn pixels(size: DesktopSize) -> u64 {
    u64::from(size.pixel_width) * u64::from(size.pixel_height)
}

/// Returns the modes that make a text as large on each display as on the
/// reference display.
///
/// The function compares the recommended sizes, and selects the sharp size with
/// the smallest ratio between the two heights of a text. If a display has no
/// sharp size, the function uses the other sizes. The result contains only
/// displays whose mode changes. A display without a physical size and a display
/// that mirrors another display keep their modes.
pub fn match_text_sizes(
    displays: &[Display],
    reference: &DisplayKey,
) -> Vec<(DisplayKey, ModeKey)> {
    let target = displays
        .iter()
        .find(|display| &display.key == reference)
        .and_then(|display| display.millimeters_per_point(display.placement.mode.size));
    let Some(target) = target else {
        return Vec::new();
    };
    displays
        .iter()
        .filter(|display| &display.key != reference && display.placement.mirrors.is_none())
        .filter_map(|display| {
            let mode = display.mode_with_size(display.closest_size(target)?)?;
            (mode != display.placement.mode).then(|| (display.key.clone(), mode))
        })
        .collect()
}

impl Display {
    /// Returns the recommended size with the width of a point that is closest to
    /// `target` in millimeters.
    fn closest_size(&self, target: f64) -> Option<DesktopSize> {
        /// Two ratios with a smaller difference are equal. The value hides the
        /// rounding of the calculation.
        const PRECISION: f64 = 1e-9;
        let mut sizes = self.recommended_sizes();
        if sizes.iter().any(|size| size.is_sharp()) {
            sizes.retain(|size| size.is_sharp());
        }
        // The first one of two equal results has the larger text.
        sizes
            .into_iter()
            .filter_map(|size| {
                let ratio = self.millimeters_per_point(size)? / target;
                Some((size, (ratio.ln().abs() / PRECISION).round()))
            })
            .min_by(|(_, first), (_, second)| first.total_cmp(second))
            .map(|(size, _)| size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Mode, PhysicalSize,
        display::tests::{display, mode, size},
    };

    fn native(size: DesktopSize) -> Mode {
        Mode {
            is_native: true,
            ..mode(size, 60)
        }
    }

    /// Returns a display with 60 hertz and a panel with this width in
    /// millimeters. The display uses the first size.
    fn panel(key: &str, width: f64, sizes: &[DesktopSize]) -> Display {
        let modes = sizes.iter().map(|size| mode(*size, 60)).collect();
        Display {
            physical_size: Some(PhysicalSize { width, height: 1. }),
            ..display(key, modes, 0, 0)
        }
    }

    fn macbook() -> Display {
        let modes = vec![
            native(size(1512, 982, 2)),
            native(size(3024, 1964, 1)),
            mode(size(1512, 945, 2), 60),
            mode(size(1512, 982, 2), 120),
            mode(size(1800, 1169, 2), 60),
            mode(size(1800, 1125, 2), 60),
            mode(size(1147, 745, 2), 60),
            mode(size(1147, 716, 2), 60),
        ];
        display("MacBook", modes, 0, 0)
    }

    fn external() -> Display {
        let modes = vec![
            native(size(1920, 1080, 2)),
            native(size(3840, 2160, 1)),
            mode(size(1920, 1080, 1), 60),
            mode(size(1920, 2160, 1), 60),
            mode(size(1680, 1050, 1), 60),
            mode(size(1280, 720, 1), 60),
            mode(size(1280, 720, 2), 60),
            mode(size(2560, 1440, 1), 60),
            mode(size(2560, 1440, 2), 60),
        ];
        display("External", modes, 0, 0)
    }

    #[test]
    fn recommended_sizes_fill_the_panel() {
        // The panel has a notch. The sizes without the area of the notch have
        // another aspect ratio.
        assert_eq!(
            macbook().sizes(SizeRange::Recommended),
            [
                size(1147, 745, 2),
                size(1512, 982, 2),
                size(1800, 1169, 2),
                size(3024, 1964, 1),
            ]
        );
        assert_eq!(
            external().sizes(SizeRange::Recommended),
            [
                size(1280, 720, 2),
                size(1920, 1080, 2),
                size(2560, 1440, 2),
                size(3840, 2160, 1),
            ]
        );
    }

    #[test]
    fn a_similar_aspect_ratio_does_not_fill_the_panel() {
        let modes = vec![
            native(size(3440, 1440, 1)),
            mode(size(2560, 1080, 1), 60),
            mode(size(1720, 720, 2), 60),
        ];
        assert_eq!(
            display("Wide", modes, 0, 0).sizes(SizeRange::Recommended),
            [size(1720, 720, 2), size(3440, 1440, 1)]
        );
    }

    #[test]
    fn all_sizes_contain_each_variant_once() {
        let sizes = external().sizes(SizeRange::All);
        assert_eq!(sizes.len(), 9);
        assert_eq!(
            sizes[..3],
            [size(1280, 720, 2), size(1280, 720, 1), size(1680, 1050, 1)]
        );
        // The MacBook offers one size with two refresh rates.
        assert_eq!(macbook().sizes(SizeRange::All).len(), 7);
    }

    #[test]
    fn both_ranges_contain_the_current_size() {
        let mut display = external();
        let current = size(1920, 1080, 1);
        display.placement.mode.size = current;
        for range in [SizeRange::Recommended, SizeRange::All] {
            let sizes = display.sizes(range);
            assert_eq!(sizes.iter().filter(|size| **size == current).count(), 1);
        }
    }

    #[test]
    fn the_next_size_changes_the_text() {
        let mut display = external();
        assert_eq!(display.next_size(true), Some(size(1280, 720, 2)));
        assert_eq!(display.next_size(false), Some(size(2560, 1440, 2)));
        display.placement.mode.size = size(1280, 720, 2);
        assert_eq!(display.next_size(true), None);
        display.placement.mode.size = size(3840, 2160, 1);
        assert_eq!(display.next_size(false), None);
        // The blurred variant has the same text as the recommended variant.
        display.placement.mode.size = size(1920, 1080, 1);
        assert_eq!(display.next_size(true), Some(size(1280, 720, 2)));
        // The current size is not a recommended size.
        display.placement.mode.size = size(1680, 1050, 1);
        assert_eq!(display.next_size(true), Some(size(1280, 720, 2)));
        assert_eq!(display.next_size(false), Some(size(1920, 1080, 2)));
    }

    /// Returns the widths that the displays get.
    fn matches(displays: &[Display]) -> Vec<(String, u32)> {
        match_text_sizes(displays, &displays[0].key)
            .into_iter()
            .map(|(key, mode)| (key.0, mode.size.width))
            .collect()
    }

    #[test]
    fn texts_get_the_size_of_the_reference() {
        // A point has 0.2 millimeters.
        let reference = panel("Reference", 300., &[size(1500, 900, 2)]);
        let sizes = [900, 2900, 3100, 3600].map(|width| size(width, 900, 2));
        let sharp = panel("Sharp", 600., &sizes);
        let blurred = panel(
            "Blurred",
            600.,
            &sizes.map(|size| DesktopSize {
                pixel_width: size.width,
                ..size
            }),
        );
        assert_eq!(
            matches(&[reference, sharp, blurred]),
            [("Sharp".to_owned(), 3100), ("Blurred".to_owned(), 3100)]
        );
    }

    #[test]
    fn a_sharp_size_is_better_than_an_exact_size() {
        let reference = panel("Reference", 300., &[size(1500, 900, 2)]);
        let sizes = [size(1000, 900, 2), size(3000, 900, 1), size(2000, 900, 2)];
        let other = panel("Other", 600., &sizes);
        assert_eq!(matches(&[reference, other]), [("Other".to_owned(), 2000)]);
    }

    #[test]
    fn the_larger_text_wins_if_two_sizes_are_equally_close() {
        let reference = panel("Reference", 300., &[size(300, 900, 2)]);
        let sizes = [size(1200, 900, 2), size(600, 900, 2), size(150, 900, 2)];
        let other = panel("Other", 300., &sizes);
        assert_eq!(matches(&[reference, other]), [("Other".to_owned(), 150)]);
    }

    #[test]
    fn some_displays_keep_their_modes() {
        let reference = panel("Reference", 300., &[size(1500, 900, 2)]);
        let sizes = [size(1000, 900, 2), size(3000, 900, 2)];
        let equal = panel("Equal", 300., &[size(1500, 900, 2)]);
        let mut projector = panel("Projector", 600., &sizes);
        projector.physical_size = None;
        let mut mirror = panel("Mirror", 600., &sizes);
        mirror.placement.mirrors = Some(reference.key.clone());
        assert_eq!(
            matches(&[reference.clone(), equal, projector.clone(), mirror]),
            []
        );
        // The reference has no size that the function can compare.
        assert_eq!(matches(&[projector, reference]), []);
    }
}
