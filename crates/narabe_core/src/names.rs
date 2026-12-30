//! The names of the displays in the app.

use std::collections::BTreeMap;

use crate::{Display, DisplayKey, Layout};

/// The name of a display of the Mac that never reported its name.
const BUILT_IN_NAME: &str = "Built-in display";
/// The name of any other display that never reported its name.
const EXTERNAL_NAME: &str = "External display";

/// Gives a name to each display without one.
///
/// `known` contains the names that the displays reported earlier. A display that
/// is not in the list gets a general name.
pub fn complete_names(displays: &mut [Display], known: &BTreeMap<DisplayKey, String>) {
    for display in displays {
        if display.name.is_empty() {
            let general = if display.is_builtin {
                BUILT_IN_NAME
            } else {
                EXTERNAL_NAME
            };
            let name = known.get(&display.key).map_or(general, String::as_str);
            name.clone_into(&mut display.name);
        }
    }
}

/// Returns a different name for each display, in the order of `displays`.
///
/// The name is the name of the model. Displays of the same model also get their
/// position, for example "Aoba 27U (left)" and "Aoba 27U (right)". The
/// function uses "left", "middle", and "right", or "top", "middle", and "bottom"
/// if the displays are on top of each other. It uses numbers for more than three
/// displays of the same model, and for displays without a clear order.
pub fn labels(displays: &[Display]) -> Vec<String> {
    let layout = Layout::of(displays);
    // The doubled coordinates of the middle are whole numbers.
    let middle = |display: &Display| {
        layout.area(&display.key).map_or((0, 0), |area| {
            (
                2 * i64::from(area.origin.x) + i64::from(area.width),
                2 * i64::from(area.origin.y) + i64::from(area.height),
            )
        })
    };
    let middles: Vec<_> = displays.iter().map(middle).collect();
    let mut labels: Vec<_> = displays
        .iter()
        .map(|display| display.name.clone())
        .collect();
    for (index, display) in displays.iter().enumerate() {
        let mut same: Vec<_> = (0..displays.len())
            .filter(|other| displays[*other].name == display.name)
            .collect();
        if same.len() == 1 {
            continue;
        }
        let words = words(&mut same, &middles);
        let position = same.iter().position(|other| *other == index);
        let number = position.unwrap_or_default();
        labels[index] = match words {
            Some(words) => format!("{} ({})", display.name, words[number]),
            None => format!("{} ({})", display.name, number + 1),
        };
    }
    labels
}

/// Sorts displays by their positions, and returns the words for the positions.
///
/// Returns `None` if there are no words. The order is then from left to right.
fn words(displays: &mut [usize], middles: &[(i64, i64)]) -> Option<&'static [&'static str]> {
    const ROW: [&[&str]; 2] = [&["left", "right"], &["left", "middle", "right"]];
    const COLUMN: [&[&str]; 2] = [&["top", "bottom"], &["top", "middle", "bottom"]];
    let count = displays.len();
    let find = |words: [&'static [&str]; 2]| words.into_iter().find(|words| words.len() == count);
    // The order is clear if each display is mainly on one side of the next one.
    displays.sort_by_key(|display| (middles[*display].1, middles[*display].0));
    let is_column = displays.windows(2).all(|pair| {
        let (width, height) = way(middles[pair[0]], middles[pair[1]]);
        height > width
    });
    if is_column && let Some(words) = find(COLUMN) {
        return Some(words);
    }
    displays.sort_by_key(|display| middles[*display]);
    let is_row = displays.windows(2).all(|pair| {
        let (width, height) = way(middles[pair[0]], middles[pair[1]]);
        width > 0 && width >= height
    });
    find(ROW).filter(|_| is_row)
}

fn way(from: (i64, i64), to: (i64, i64)) -> (u64, u64) {
    (from.0.abs_diff(to.0), from.1.abs_diff(to.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::tests::{display, mode, size};

    /// Returns the labels of displays with 1600 × 900 points and a name and a
    /// position.
    fn labels_of(displays: &[(&str, i32, i32)]) -> Vec<String> {
        labels(&with_positions(displays))
    }

    fn with_positions(displays: &[(&str, i32, i32)]) -> Vec<Display> {
        let modes = vec![mode(size(1600, 900, 1), 60)];
        let display = |(index, &(name, x, y)): (usize, &(&str, _, _))| Display {
            name: name.to_owned(),
            ..display(&index.to_string(), modes.clone(), x, y)
        };
        displays.iter().enumerate().map(display).collect()
    }

    #[test]
    fn different_models_have_the_name_of_the_model() {
        assert_eq!(
            labels_of(&[("MacBook", 0, 0), ("Aoba", 1600, 0)]),
            ["MacBook", "Aoba"]
        );
        assert!(labels_of(&[]).is_empty());
    }

    #[test]
    fn displays_of_the_same_model_have_their_position() {
        assert_eq!(
            labels_of(&[("Aoba", 0, 0), ("MacBook", 1600, 0), ("Aoba", -1600, 300)]),
            ["Aoba (right)", "MacBook", "Aoba (left)"]
        );
        assert_eq!(
            labels_of(&[("Aoba", 0, 0), ("Aoba", 700, -900)]),
            ["Aoba (bottom)", "Aoba (top)"]
        );
        assert_eq!(
            labels_of(&[("Aoba", 0, 0), ("Aoba", 1600, 0), ("Aoba", -1600, 0)]),
            ["Aoba (middle)", "Aoba (right)", "Aoba (left)"]
        );
        assert_eq!(
            labels_of(&[("Aoba", 0, 0), ("Aoba", 0, 900), ("Aoba", 0, -900)]),
            ["Aoba (middle)", "Aoba (bottom)", "Aoba (top)"]
        );
    }

    #[test]
    fn the_middle_of_the_display_decides() {
        let mut displays = with_positions(&[("Aoba", 0, 0), ("Aoba", 100, 900)]);
        // The lower display is so wide that its middle is far on the right.
        displays[1].placement.mode.size.width = 5000;
        assert_eq!(labels(&displays), ["Aoba (left)", "Aoba (right)"]);
    }

    #[test]
    fn a_display_without_a_name_has_the_last_known_one() {
        let mut displays =
            with_positions(&[("", 0, 0), ("", 1600, 0), ("", 3200, 0), ("Aoba", 4800, 0)]);
        displays[1].is_builtin = true;
        let known = [
            (displays[2].key.clone(), "Studio Display".to_owned()),
            (displays[3].key.clone(), "Earlier name".to_owned()),
        ];
        complete_names(&mut displays, &known.into());
        let names: Vec<_> = displays.iter().map(|display| &*display.name).collect();
        assert_eq!(
            names,
            [
                "External display",
                "Built-in display",
                "Studio Display",
                "Aoba"
            ]
        );
    }

    #[test]
    fn displays_without_a_clear_order_have_numbers() {
        // Two displays in a row, and a display below the right one.
        assert_eq!(
            labels_of(&[("Aoba", 0, 0), ("Aoba", 1600, 0), ("Aoba", 1600, 900)]),
            ["Aoba (1)", "Aoba (2)", "Aoba (3)"]
        );
        assert_eq!(
            labels_of(&[
                ("Aoba", 0, 0),
                ("Aoba", 1600, 0),
                ("Aoba", 3200, 0),
                ("Aoba", -1600, 0)
            ]),
            ["Aoba (2)", "Aoba (3)", "Aoba (4)", "Aoba (1)"]
        );
        let mut displays = with_positions(&[("Aoba", 0, 0), ("Aoba", 0, 0)]);
        displays[1].placement.mirrors = Some(displays[0].key.clone());
        displays[1].placement.mode.size.width = 5000;
        assert_eq!(labels(&displays), ["Aoba (1)", "Aoba (2)"]);
    }
}
