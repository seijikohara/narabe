//! The geometry of the drawing in the panel.
//!
//! macOS knows the positions of the displays only in points. A point has another
//! size on each display. The drawing shows the real sizes, so this module attaches
//! the displays to each other in millimeters.

use narabe_core::{Display, DisplayKey, Layout, Point, Rect, Side};

/// The width of a point in millimeters on a display that does not report its
/// size. The value is the one of the displays of Apple (110 pixels per inch).
const USUAL_POINT: f64 = 0.23;
/// Two displays that overlap less do not overlap in reality. The value in
/// millimeters hides the rounding of the calculation.
const PRECISION: f64 = 0.01;

/// An area of the desktop. The unit is a point or a millimeter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The displays with their real sizes in millimeters. A display that mirrors
/// another display has no area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing(Vec<(DisplayKey, Area)>);

/// The result of a drag that has not ended yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    /// The arrangement after the end of the drag.
    pub layout: Layout,
    /// The drawing of this arrangement. The displays that do not move are at the
    /// same position as before.
    pub drawing: Drawing,
}

impl From<Rect> for Area {
    fn from(rect: Rect) -> Self {
        Self {
            x: rect.origin.x.into(),
            y: rect.origin.y.into(),
            width: rect.width.into(),
            height: rect.height.into(),
        }
    }
}

impl Area {
    fn right(&self) -> f64 {
        self.x + self.width
    }

    fn bottom(&self) -> f64 {
        self.y + self.height
    }

    fn translated(self, x: f64, y: f64) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
            ..self
        }
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }

    /// Returns the square of the distance between the middles of the areas.
    fn distance(&self, other: &Self) -> f64 {
        let x = self.x + self.width / 2. - (other.x + other.width / 2.);
        let y = self.y + self.height / 2. - (other.y + other.height / 2.);
        x * x + y * y
    }

    /// Returns the side of this area at which the other area is, and the
    /// distance. The distance is negative if the areas overlap.
    fn side(&self, other: &Self) -> (Side, f64) {
        let distances = [
            (Side::Left, self.x - other.right()),
            (Side::Right, other.x - self.right()),
            (Side::Above, self.y - other.bottom()),
            (Side::Below, other.y - self.bottom()),
        ];
        distances
            .into_iter()
            .max_by(|(_, first), (_, second)| first.total_cmp(second))
            .unwrap_or((Side::Right, 0.))
    }

    fn touches(&self, other: &Self) -> bool {
        let shares_columns = self.x < other.right() && other.x < self.right();
        let shares_rows = self.y < other.bottom() && other.y < self.bottom();
        match self.side(other) {
            (Side::Left | Side::Right, distance) => distance.abs() < PRECISION && shares_rows,
            (Side::Above | Side::Below, distance) => distance.abs() < PRECISION && shares_columns,
        }
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.side(other).1 < -PRECISION
    }

    /// Returns an area with the size of `size` at this area.
    ///
    /// `from` contains this area and the other area in the other unit. The result
    /// has the same alignment as the two areas there.
    fn attach(&self, side: Side, size: Self, from: (&Self, &Self)) -> Self {
        let (fixed, moved) = from;
        let x = || {
            let from = (fixed.width, moved.width);
            self.x + along(moved.x - fixed.x, from, (self.width, size.width))
        };
        let y = || {
            let from = (fixed.height, moved.height);
            self.y + along(moved.y - fixed.y, from, (self.height, size.height))
        };
        let (x, y) = match side {
            Side::Left => (self.x - size.width, y()),
            Side::Right => (self.right(), y()),
            Side::Above => (x(), self.y - size.height),
            Side::Below => (x(), self.bottom()),
        };
        Self { x, y, ..size }
    }
}

/// Converts the position of a display along the edge of another display to
/// another unit.
///
/// `from` and `to` contain the lengths of the fixed and of the moved edge. The
/// function keeps the alignment of both ends and of the middle, if both units
/// have the same longer edge. Otherwise it keeps only the alignment of the
/// middle.
fn along(offset: f64, from: (f64, f64), to: (f64, f64)) -> f64 {
    let marks = |(fixed, moved): (f64, f64)| {
        let difference = fixed - moved;
        [-moved, difference.min(0.), difference.max(0.), fixed]
    };
    let (mut source, mut target) = (marks(from).to_vec(), marks(to).to_vec());
    let has_same_order = (from.0 - from.1) * (to.0 - to.1) > 0.;
    if !has_same_order {
        source = vec![source[0], source[3]];
        target = vec![target[0], target[3]];
    }
    let end = source
        .iter()
        .skip(1)
        .position(|mark| offset <= *mark)
        .map_or(source.len() - 1, |index| index + 1);
    let part = (offset - source[end - 1]) / (source[end] - source[end - 1]);
    target[end - 1] + part.clamp(0., 1.) * (target[end] - target[end - 1])
}

impl Drawing {
    pub fn of(displays: &[Display], layout: &Layout) -> Self {
        let mut waiting: Vec<_> = displays
            .iter()
            .filter_map(|display| {
                let placement = layout.placement(&display.key)?;
                let points = Area::from(layout.area(&display.key)?);
                let size = display.physical_size;
                let real = Area {
                    x: 0.,
                    y: 0.,
                    width: size.map_or(points.width * USUAL_POINT, |size| size.width),
                    height: size.map_or(points.height * USUAL_POINT, |size| size.height),
                };
                let is_visible = placement.mirrors.is_none();
                is_visible.then(|| (display.key.clone(), points, real))
            })
            .collect();
        if waiting.is_empty() {
            return Self::default();
        }
        let main = layout.main();
        let first = waiting.iter().position(|(key, ..)| Some(key) == main);
        let mut placed = vec![waiting.remove(first.unwrap_or_default())];
        while !waiting.is_empty() {
            let next = waiting
                .iter()
                .enumerate()
                .find_map(|(index, (_, area, _))| {
                    let neighbor = placed.iter().find(|(_, other, _)| other.touches(area))?;
                    Some((index, neighbor.1, neighbor.2))
                });
            // The rules of the layout guarantee a neighbor.
            let (index, points, real) = next.unwrap_or((0, placed[0].1, placed[0].2));
            let (key, area, size) = waiting.remove(index);
            let (side, _) = points.side(&area);
            placed.push((key, area, real.attach(side, size, (&points, &area))));
        }
        let areas: Vec<_> = placed.iter().map(|(.., real)| *real).collect();
        let has_overlap = (1..areas.len()).any(|index| {
            areas[..index]
                .iter()
                .any(|area| area.overlaps(&areas[index]))
        });
        // Displays around a corner can have no place with their real sizes. Their
        // sizes in points always have one.
        let shown = placed.into_iter().map(|(key, points, real)| {
            let scaled = Area {
                x: points.x * USUAL_POINT,
                y: points.y * USUAL_POINT,
                width: points.width * USUAL_POINT,
                height: points.height * USUAL_POINT,
            };
            (key, if has_overlap { scaled } else { real })
        });
        Self(shown.collect())
    }

    pub fn areas(&self) -> impl Iterator<Item = (&DisplayKey, Area)> {
        self.0.iter().map(|(key, area)| (key, *area))
    }

    pub fn area(&self, key: &DisplayKey) -> Option<Area> {
        self.areas()
            .find(|(other, _)| *other == key)
            .map(|(_, area)| area)
    }

    /// Returns the display at a position in millimeters.
    pub fn display_at(&self, x: f64, y: f64) -> Option<&DisplayKey> {
        self.areas()
            .find(|(_, area)| area.contains(x, y))
            .map(|(key, _)| key)
    }

    /// Returns the nearest display on a side of another display.
    pub fn next(&self, key: &DisplayKey, side: Side) -> Option<&DisplayKey> {
        let area = self.area(key)?;
        self.areas()
            .filter(|(other_key, other)| *other_key != key && area.side(other).0 == side)
            .min_by(|(_, first), (_, second)| {
                area.distance(first).total_cmp(&area.distance(second))
            })
            .map(|(other_key, _)| other_key)
    }

    /// Returns the smallest area that contains all displays.
    pub fn bounds(&self) -> Area {
        let edge = |edge: fn(&Area) -> f64, select: fn(f64, f64) -> f64| {
            let edges = self.0.iter().map(|(_, area)| edge(area));
            edges.reduce(select).unwrap_or_default()
        };
        let (x, y) = (edge(|area| area.x, f64::min), edge(|area| area.y, f64::min));
        Area {
            x,
            y,
            width: edge(Area::right, f64::max) - x,
            height: edge(Area::bottom, f64::max) - y,
        }
    }

    /// Moves a display by a distance in millimeters.
    ///
    /// Returns `None` if the display has no other display that it could touch.
    pub fn move_by(
        &self,
        key: &DisplayKey,
        distance: (f64, f64),
        displays: &[Display],
        layout: &Layout,
    ) -> Option<Move> {
        let moved = self.area(key)?.translated(distance.0, distance.1);
        let (fixed_key, fixed) =
            self.areas()
                .filter(|(other, _)| *other != key)
                .min_by(|(_, first), (_, second)| {
                    first.side(&moved).1.total_cmp(&second.side(&moved).1)
                })?;
        let points = Area::from(layout.area(fixed_key)?);
        let size = Area::from(layout.area(key)?);
        let (side, _) = fixed.side(&moved);
        let target = points.attach(side, size, (&fixed, &moved));
        let mut layout = layout.clone();
        layout.move_to(
            key,
            Point {
                x: target.x.round() as i32,
                y: target.y.round() as i32,
            },
        );
        let mut drawing = Self::of(displays, &layout);
        let now = drawing.area(fixed_key)?;
        for (_, area) in &mut drawing.0 {
            *area = area.translated(fixed.x - now.x, fixed.y - now.y);
        }
        Some(Move { layout, drawing })
    }
}

/// Returns a display that touches a display, and the side of it at which the
/// display is. The function prefers the main display, because the user knows it.
pub fn neighbor<'a>(layout: &'a Layout, key: &DisplayKey) -> Option<(Side, &'a DisplayKey)> {
    let area = Area::from(layout.area(key)?);
    let main = layout.main();
    let others = layout.placements.iter();
    others
        .filter(|other| &other.key != key && other.mirrors.is_none())
        .filter_map(|other| {
            let other_area = Area::from(layout.area(&other.key)?);
            let side = other_area.side(&area).0;
            other_area.touches(&area).then_some((side, &other.key))
        })
        .max_by_key(|(_, other)| Some(*other) == main)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{self, BUILT_IN, LEFT, RIGHT, key};

    fn drawing(displays: &[Display]) -> Drawing {
        Drawing::of(displays, &Layout::of(displays))
    }

    #[test]
    fn the_drawing_has_the_real_sizes() {
        let drawing = drawing(&fixtures::displays());
        let built_in = drawing.area(&key(BUILT_IN)).unwrap();
        assert_eq!((built_in.width, built_in.height), (302., 196.));
        assert_eq!(drawing.area(&key(RIGHT)).unwrap().x, 598.);
        // The lower edges are aligned in points, so they are aligned here.
        assert!((built_in.bottom() - 341.).abs() < PRECISION);
        assert_eq!(drawing.bounds().width, 598. + 598. + 302.);
    }

    #[test]
    fn a_position_along_an_edge_survives_the_way_there_and_back() {
        for (from, to) in [
            ((1_080., 982.), (341., 196.)),
            ((982., 1_080.), (196., 341.)),
            // The larger desktop is on the smaller display.
            ((720., 982.), (341., 196.)),
            ((1_080., 1_080.), (341., 341.)),
        ] {
            for offset in [-900., -300., -40., 0., 40., 90., 300., 700.] {
                let there = along(offset, from, to);
                let back = along(there, to, from);
                assert!((back - offset).abs() < 1e-6, "{offset} in {from:?}: {back}");
            }
        }
        // The upper edges, the lower edges, and the middles stay aligned.
        assert_eq!(along(0., (1_080., 982.), (341., 196.)), 0.);
        assert_eq!(along(98., (1_080., 982.), (341., 196.)), 145.);
        assert_eq!(along(49., (1_080., 982.), (341., 196.)), 72.5);
        assert_eq!(along(-131., (720., 982.), (341., 196.)), 72.5);
    }

    #[test]
    fn a_drag_moves_a_display_to_the_other_side() {
        let displays = fixtures::displays();
        let layout = Layout::of(&displays);
        let drawing = Drawing::of(&displays, &layout);
        let distance = (-(598. * 2. + 302.), 0.);
        let end = drawing
            .move_by(&key(BUILT_IN), distance, &displays, &layout)
            .unwrap();
        let area = end.layout.area(&key(BUILT_IN)).unwrap();
        assert_eq!(area.origin, Point { x: -1_512, y: 98 });
        // The other displays do not move in the drawing.
        for name in [LEFT, RIGHT] {
            assert_eq!(end.drawing.area(&key(name)), drawing.area(&key(name)));
        }
    }

    #[test]
    fn a_drag_without_a_distance_changes_nothing() {
        let displays = fixtures::displays();
        let layout = Layout::of(&displays);
        let drawing = Drawing::of(&displays, &layout);
        for display in &displays {
            let end = drawing.move_by(&display.key, (0., 0.), &displays, &layout);
            assert_eq!(end.unwrap().layout, layout, "{:?}", display.key);
        }
    }

    #[test]
    fn a_side_has_one_next_display() {
        let drawing = drawing(&fixtures::displays());
        let (left, right, built_in) = (key(LEFT), key(RIGHT), key(BUILT_IN));
        assert_eq!(drawing.next(&left, Side::Right), Some(&right));
        assert_eq!(drawing.next(&built_in, Side::Left), Some(&right));
        assert_eq!(drawing.next(&built_in, Side::Right), None);
        assert_eq!(drawing.next(&left, Side::Below), None);
    }

    #[test]
    fn the_main_display_is_the_preferred_neighbor() {
        let mut displays = fixtures::displays();
        let neighbor = |displays: &[Display], name| {
            let layout = Layout::of(displays);
            neighbor(&layout, &key(name)).map(|(side, key)| (side, key.0.clone()))
        };
        assert_eq!(
            neighbor(&displays, BUILT_IN),
            Some((Side::Right, RIGHT.to_owned()))
        );
        // The MacBook touches both external displays.
        displays[2].placement.origin = Point { x: 1_200, y: 1_080 };
        for _ in 0..2 {
            assert_eq!(
                neighbor(&displays, BUILT_IN),
                Some((Side::Below, LEFT.to_owned()))
            );
            displays.reverse();
        }
        assert_eq!(neighbor(&[fixtures::built_in()], BUILT_IN), None);
    }

    #[test]
    fn a_single_display_does_not_move() {
        let displays = [fixtures::built_in()];
        let layout = Layout::of(&displays);
        let drawing = Drawing::of(&displays, &layout);
        let end = drawing.move_by(&key(BUILT_IN), (50., 0.), &displays, &layout);
        assert_eq!(end, None);
    }

    #[test]
    fn a_display_without_a_size_is_visible() {
        let mut display = fixtures::built_in();
        display.physical_size = None;
        let area = drawing(&[display]).bounds();
        assert_eq!(area.width, 1_512. * USUAL_POINT);
    }

    #[test]
    fn displays_never_overlap() {
        // The MacBook is below both external displays. It is wide in points and
        // narrow in reality.
        let mut displays = fixtures::displays();
        displays[2].placement.origin = Point { x: 1_200, y: 1_080 };
        let layout = Layout::of(&displays);
        for _ in 0..2 {
            let areas: Vec<_> = Drawing::of(&displays, &layout)
                .areas()
                .map(|(_, area)| area)
                .collect();
            for index in 1..areas.len() {
                for other in &areas[..index] {
                    assert!(!other.overlaps(&areas[index]), "{areas:?}");
                }
            }
            displays.reverse();
        }
    }
}
