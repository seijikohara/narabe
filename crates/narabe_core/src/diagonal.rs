//! The diagonal of a display that the user enters.

use serde::{Deserialize, Serialize};

use crate::{Display, PhysicalSize};

const MILLIMETERS_PER_INCH: f64 = 25.4;
const MILLIMETERS_PER_CENTIMETER: f64 = 10.;

/// The length of the diagonal of a panel or of a projection.
///
/// The value is always between [`Self::MINIMUM`] and [`Self::MAXIMUM`], also after
/// the app reads it from the settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "f64", into = "f64")]
pub struct Diagonal(f64);

impl Diagonal {
    /// The smallest length in millimeters: 5 inches. The smallest portable displays
    /// have 7 inches.
    pub const MINIMUM: f64 = 5. * MILLIMETERS_PER_INCH;
    /// The largest length in millimeters: 500 inches. Projectors for a large room
    /// have images with up to 300 inches.
    pub const MAXIMUM: f64 = 500. * MILLIMETERS_PER_INCH;

    /// Returns `None` if no display has this length in millimeters.
    pub fn new(millimeters: f64) -> Option<Self> {
        (Self::MINIMUM..=Self::MAXIMUM)
            .contains(&millimeters)
            .then_some(Self(millimeters))
    }
}

impl TryFrom<f64> for Diagonal {
    type Error = String;

    fn try_from(millimeters: f64) -> Result<Self, Self::Error> {
        Self::new(millimeters).ok_or_else(|| format!("no display has {millimeters} mm"))
    }
}

impl From<Diagonal> for f64 {
    fn from(diagonal: Diagonal) -> Self {
        diagonal.0
    }
}

/// The unit in which the user reads and enters the diagonal of a display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LengthUnit {
    /// The unit in regions without the metric system.
    Inches,
    /// The unit in regions with the metric system.
    Centimeters,
}

impl LengthUnit {
    const fn millimeters(self) -> f64 {
        match self {
            Self::Inches => MILLIMETERS_PER_INCH,
            Self::Centimeters => MILLIMETERS_PER_CENTIMETER,
        }
    }

    /// Returns the name in a sentence, for example "inches".
    pub const fn name(self) -> &'static str {
        match self {
            Self::Inches => "inches",
            Self::Centimeters => "centimeters",
        }
    }

    /// Returns the symbol after a number, for example "in".
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Inches => "in",
            Self::Centimeters => "cm",
        }
    }

    /// Returns a length in this unit with one decimal place and without the symbol.
    pub fn number(self, millimeters: f64) -> String {
        format!("{:.1}", millimeters / self.millimeters())
    }

    /// Reads a number in this unit. The decimal separator is a point or a comma.
    ///
    /// Returns `None` if the text is not a number, or if no display has this length.
    pub fn diagonal(self, text: &str) -> Option<Diagonal> {
        let number: f64 = text.trim().replace(',', ".").parse().ok()?;
        Diagonal::new(number * self.millimeters())
    }

    /// Returns the smallest and the largest whole number that [`Self::diagonal`]
    /// accepts.
    pub fn limits(self) -> (f64, f64) {
        (
            (Diagonal::MINIMUM / self.millimeters()).ceil(),
            (Diagonal::MAXIMUM / self.millimeters()).floor(),
        )
    }
}

impl Display {
    /// Returns the length of the diagonal in millimeters.
    pub fn diagonal(&self) -> Option<f64> {
        self.physical_size.map(|size| size.width.hypot(size.height))
    }

    /// Replaces the reported size with a size that has this diagonal and the
    /// proportions of the native mode.
    pub fn set_diagonal(&mut self, Diagonal(diagonal): Diagonal) {
        if let Some(ratio) = self.panel_aspect_ratio() {
            let height = diagonal / ratio.hypot(1.);
            self.physical_size = Some(PhysicalSize {
                width: height * ratio,
                height,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::tests::{display, mode, size};

    #[test]
    fn a_diagonal_has_the_proportions_of_the_panel() {
        for (width, height, expected) in
            [(1920, 1080, (597.7, 336.2)), (1080, 1920, (336.2, 597.7))]
        {
            let mut native = mode(size(width, height, 2), 60);
            native.is_native = true;
            // The current mode has other proportions.
            let mut display = display("A", vec![mode(size(1024, 768, 1), 60), native], 0, 0);
            assert_eq!(display.diagonal(), None);
            display.set_diagonal(LengthUnit::Inches.diagonal("27").unwrap());
            let size = display.physical_size.unwrap();
            assert!((size.width - expected.0).abs() < 0.1, "{size:?}");
            assert!((size.height - expected.1).abs() < 0.1, "{size:?}");
            let diagonal = display.diagonal().unwrap();
            assert_eq!(LengthUnit::Inches.number(diagonal), "27.0");
            assert_eq!(LengthUnit::Centimeters.number(diagonal), "68.6");
        }
    }

    #[test]
    fn only_a_plausible_number_is_a_diagonal() {
        use LengthUnit::{Centimeters, Inches};
        for (unit, text, millimeters) in [
            (Inches, "27", 685.8),
            (Inches, " 27.5 ", 698.5),
            (Inches, "5", 127.),
            (Inches, "500", 12_700.),
            (Centimeters, "68,6", 686.),
            (Centimeters, "13", 130.),
            (Centimeters, "1270", 12_700.),
        ] {
            let diagonal = unit.diagonal(text).map(f64::from);
            let difference = diagonal.unwrap() - millimeters;
            assert!(difference.abs() < 1e-6, "{text}: {diagonal:?}");
        }
        for text in [
            "", "0", "-27", "4.9", "500.1", "1e9", "inf", "NaN", "27 in", "1,000.5",
        ] {
            assert_eq!(Inches.diagonal(text), None, "{text}");
        }
        assert_eq!(Inches.limits(), (5., 500.));
        assert_eq!(Centimeters.limits(), (13., 1_270.));
    }
}
