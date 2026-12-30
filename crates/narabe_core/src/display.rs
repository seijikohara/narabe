//! A display and its modes.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::Point;

/// Identifies a display. The key stays the same when the user disconnects the
/// display or restarts the Mac.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DisplayKey(pub String);

/// A connected display.
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    /// The identifier that macOS uses while the display is connected.
    pub id: u32,
    /// The permanent identifier.
    pub key: DisplayKey,
    /// The name of the model, for example "Studio Display". The name is empty if
    /// macOS does not report it. See [`complete_names`](crate::complete_names).
    pub name: String,
    /// Whether the display is a part of the Mac.
    pub is_builtin: bool,
    /// The size of the visible area. `None` if the display does not report a
    /// plausible size. A projector is an example.
    pub physical_size: Option<PhysicalSize>,
    /// The modes that macOS offers for the desktop, without duplicates.
    pub modes: Vec<Mode>,
    /// The current mode and position.
    pub placement: Placement,
}

/// A size in millimeters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicalSize {
    /// The width in millimeters.
    pub width: f64,
    /// The height in millimeters.
    pub height: f64,
}

/// A mode of a display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    /// The values that identify the mode.
    pub key: ModeKey,
    /// Whether the mode uses each pixel of the panel.
    pub is_native: bool,
}

/// Identifies a mode of a display.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModeKey {
    /// The size of the desktop.
    pub size: DesktopSize,
    /// The refresh rate.
    pub refresh_rate: RefreshRate,
}

/// The size of the desktop on a display.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DesktopSize {
    /// The width in points. Apps measure texts and windows in points.
    pub width: u32,
    /// The height in points.
    pub height: u32,
    /// The width of the image that the Mac draws.
    pub pixel_width: u32,
    /// The height of the image that the Mac draws.
    pub pixel_height: u32,
}

/// A refresh rate in thousandths of a hertz.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RefreshRate(pub u32);

/// The mode and the position of a display.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    /// The display.
    pub key: DisplayKey,
    /// The mode.
    pub mode: ModeKey,
    /// The position of the upper left corner in points. The main display has the
    /// position (0, 0).
    pub origin: Point,
    /// The display whose image this display shows.
    pub mirrors: Option<DisplayKey>,
}

impl Display {
    /// Returns the width of one point in millimeters with this size of the
    /// desktop. The size of a text on the display is proportional to the value.
    pub fn millimeters_per_point(&self, size: DesktopSize) -> Option<f64> {
        let panel = self.physical_size?;
        (size.width > 0).then(|| panel.width / f64::from(size.width))
    }

    /// Returns the refresh rates for a size of the desktop, the highest first.
    pub fn refresh_rates(&self, size: DesktopSize) -> Vec<RefreshRate> {
        let mut rates: Vec<_> = self
            .modes
            .iter()
            .filter(|mode| mode.key.size == size)
            .map(|mode| mode.key.refresh_rate)
            .collect();
        rates.sort_unstable_by(|first, second| second.cmp(first));
        rates.dedup();
        rates
    }

    /// Returns the mode for a size of the desktop. The function keeps the current
    /// refresh rate if possible, and otherwise selects the highest rate.
    ///
    /// Returns `None` if the display has no mode with this size.
    pub fn mode_with_size(&self, size: DesktopSize) -> Option<ModeKey> {
        let rates = self.refresh_rates(size);
        let current = self.placement.mode.refresh_rate;
        let refresh_rate = if rates.contains(&current) {
            current
        } else {
            *rates.first()?
        };
        Some(ModeKey { size, refresh_rate })
    }

    /// Returns whether the display is the main display.
    pub fn is_main(&self) -> bool {
        self.placement.origin == Point::default() && self.placement.mirrors.is_none()
    }
}

impl DesktopSize {
    /// Returns whether the Mac draws at least two pixels for each point, so that
    /// texts are sharp.
    pub fn is_sharp(self) -> bool {
        self.pixel_width >= 2 * self.width
    }
}

/// Writes the size in points, for example "1920 × 1080".
impl fmt::Display for DesktopSize {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} × {}", self.width, self.height)
    }
}

/// Writes the rate with at most two decimal places, for example "59.94 Hz".
impl fmt::Display for RefreshRate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        /// The number of thousandths in the last decimal place of the text.
        const PRECISION: u32 = 10;
        let hundredths = (self.0 + PRECISION / 2) / PRECISION;
        let (whole, fraction) = (hundredths / 100, hundredths % 100);
        match (fraction / 10, fraction % 10) {
            (0, 0) => write!(formatter, "{whole} Hz"),
            (tenths, 0) => write!(formatter, "{whole}.{tenths} Hz"),
            _ => write!(formatter, "{whole}.{fraction:02} Hz"),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Returns a size with a number of pixels for each point.
    pub(crate) fn size(width: u32, height: u32, scale: u32) -> DesktopSize {
        DesktopSize {
            width,
            height,
            pixel_width: width * scale,
            pixel_height: height * scale,
        }
    }

    pub(crate) fn mode(size: DesktopSize, hertz: u32) -> Mode {
        Mode {
            key: ModeKey {
                size,
                refresh_rate: RefreshRate(hertz * 1000),
            },
            is_native: false,
        }
    }

    /// Returns a display that uses its first mode. The key is also the name.
    pub(crate) fn display(key: &str, modes: Vec<Mode>, x: i32, y: i32) -> Display {
        let key_of_display = DisplayKey(key.to_owned());
        Display {
            id: 1,
            key: key_of_display.clone(),
            name: key.to_owned(),
            is_builtin: false,
            physical_size: None,
            placement: Placement {
                key: key_of_display,
                mode: modes[0].key,
                origin: Point { x, y },
                mirrors: None,
            },
            modes,
        }
    }

    #[test]
    fn a_point_is_larger_with_a_smaller_desktop() {
        let small = size(1920, 1080, 2);
        let large = size(3840, 2160, 1);
        let mut display = display("A", vec![mode(small, 60)], 0, 0);
        assert_eq!(display.millimeters_per_point(small), None);
        display.physical_size = Some(PhysicalSize {
            width: 576.,
            height: 324.,
        });
        assert_eq!(display.millimeters_per_point(small), Some(0.3));
        assert_eq!(display.millimeters_per_point(large), Some(0.15));
    }

    #[test]
    fn a_new_size_keeps_the_refresh_rate_if_possible() {
        let [current, same_rate, other_rates, missing] =
            [1000, 1100, 1200, 1300].map(|width| size(width, 800, 2));
        let modes = vec![
            mode(current, 60),
            mode(same_rate, 120),
            mode(same_rate, 60),
            mode(other_rates, 50),
            mode(other_rates, 144),
            mode(other_rates, 50),
        ];
        let display = display("A", modes, 0, 0);
        assert_eq!(
            display.refresh_rates(other_rates),
            [RefreshRate(144_000), RefreshRate(50_000)]
        );
        let rate = |size| display.mode_with_size(size).map(|mode| mode.refresh_rate);
        assert_eq!(rate(same_rate), Some(RefreshRate(60_000)));
        assert_eq!(rate(other_rates), Some(RefreshRate(144_000)));
        assert_eq!(rate(missing), None);
        // The variant with another number of pixels is another size.
        assert_eq!(rate(size(1100, 800, 1)), None);
    }

    #[test]
    fn a_refresh_rate_has_at_most_two_decimal_places() {
        for (rate, text) in [
            (60_000, "60 Hz"),
            (59_940, "59.94 Hz"),
            (59_500, "59.5 Hz"),
            (60_050, "60.05 Hz"),
            (119_880, "119.88 Hz"),
            (59_997, "60 Hz"),
            (47_952, "47.95 Hz"),
        ] {
            assert_eq!(RefreshRate(rate).to_string(), text);
        }
    }
}
