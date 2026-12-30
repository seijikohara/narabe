//! The arrangement of the displays.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{Display, DisplayKey, ModeKey, Placement};

/// The distance in points within which a moved display aligns with the display
/// that it touches. The value is about 4 % of the height of a 4K desktop.
const ALIGNMENT_DISTANCE: u32 = 80;

/// A position on the desktop in points. `y` increases downward.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Point {
    /// The horizontal position.
    pub x: i32,
    /// The vertical position.
    pub y: i32,
}

/// An area of the desktop in points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    /// The upper left corner.
    pub origin: Point,
    /// The width.
    pub width: u32,
    /// The height.
    pub height: u32,
}

/// A side of a display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The side with the smaller `x`.
    Left,
    /// The side with the larger `x`.
    Right,
    /// The side with the smaller `y`.
    Above,
    /// The side with the larger `y`.
    Below,
}

/// The modes and the positions of all connected displays.
///
/// Each change keeps the rules of macOS:
///
/// - The main display has the position (0, 0).
/// - Two displays never overlap.
/// - Each display touches another display along an edge, so the pointer reaches
///   all displays.
///
/// A display that mirrors another display has the position of that display, and
/// the rules do not apply to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Layout {
    /// The placements, in the order of the displays.
    pub placements: Vec<Placement>,
}

impl Layout {
    /// Returns the current arrangement.
    pub fn of(displays: &[Display]) -> Self {
        Self {
            placements: displays
                .iter()
                .map(|display| display.placement.clone())
                .collect(),
        }
    }

    /// Returns the placement of a display.
    pub fn placement(&self, key: &DisplayKey) -> Option<&Placement> {
        self.placements
            .iter()
            .find(|placement| &placement.key == key)
    }

    /// Returns whether exactly the displays of the arrangement are connected.
    pub fn matches(&self, displays: &[Display]) -> bool {
        self.keys() == displays.iter().map(|display| &display.key).collect()
    }

    pub(crate) fn keys(&self) -> BTreeSet<&DisplayKey> {
        let placements = self.placements.iter();
        placements.map(|placement| &placement.key).collect()
    }

    /// Returns the part of the arrangement for the connected displays, in their
    /// order.
    ///
    /// If a display is missing, the function repairs the positions. A display that
    /// mirrors a missing display then shows its own image.
    pub fn for_displays(&self, displays: &[Display]) -> Self {
        let placements = displays
            .iter()
            .filter_map(|display| self.placement(&display.key).cloned())
            .collect();
        let mut layout = Self { placements };
        if layout.placements.len() < self.placements.len() {
            let is_connected = |key: &DisplayKey| displays.iter().any(|other| &other.key == key);
            for placement in &mut layout.placements {
                placement.mirrors.take_if(|source| !is_connected(source));
            }
            layout.repair();
        }
        layout
    }

    /// Returns whether the displays have this arrangement now. The order of the
    /// displays and further displays do not count.
    pub fn is_current(&self, displays: &[Display]) -> bool {
        let is_current = |placement| {
            let mut displays = displays.iter();
            displays.any(|display| &display.placement == placement)
        };
        self.placements.iter().all(is_current)
    }

    /// Returns the area of a display on the desktop. A display that mirrors another
    /// display has the area of that display.
    pub fn area(&self, key: &DisplayKey) -> Option<Rect> {
        let placement = self.placement(key)?;
        let visible = match &placement.mirrors {
            Some(source) => self.placement(source)?,
            None => placement,
        };
        Some(Rect::of(visible))
    }

    /// Returns the smallest area that contains all displays.
    pub fn bounds(&self) -> Option<Rect> {
        let areas = areas(&self.tiles());
        let origin = Point {
            x: areas.iter().map(|area| area.origin.x).min()?,
            y: areas.iter().map(|area| area.origin.y).min()?,
        };
        Some(Rect {
            origin,
            width: areas.iter().map(Rect::right).max()?.abs_diff(origin.x),
            height: areas.iter().map(Rect::bottom).max()?.abs_diff(origin.y),
        })
    }

    /// Returns the display at the position (0, 0) that mirrors no other display.
    pub fn main(&self) -> Option<&DisplayKey> {
        self.placements
            .iter()
            .find(|placement| placement.origin == Point::default() && placement.mirrors.is_none())
            .map(|placement| &placement.key)
    }

    /// Changes the mode of a display.
    ///
    /// Displays on the right and below move by the change of the size, so the
    /// arrangement looks the same.
    pub fn set_mode(&mut self, key: &DisplayKey, mode: ModeKey) {
        let Some(index) = self.index(key) else {
            return;
        };
        let mut tiles = self.tiles();
        // A display that mirrors another display has no tile.
        if let Some(tile) = position_of(index, &tiles) {
            resize(&mut tiles, tile, mode.size.width, mode.size.height);
        }
        self.placements[index].mode = mode;
        self.settle(tiles, self.main_index());
    }

    /// Makes a display the main display. No display moves relative to another
    /// display.
    ///
    /// If the display mirrors another display, that display becomes the main
    /// display.
    pub fn set_main(&mut self, key: &DisplayKey) {
        let Some(placement) = self.placement(key) else {
            return;
        };
        if let Some(main) = self.index(placement.mirrors.as_ref().unwrap_or(key)) {
            self.settle(self.tiles(), main);
        }
    }

    /// Moves a display near a position.
    ///
    /// The display snaps to the nearest position that keeps the rules. Within a
    /// short distance, it also aligns with the edges and the middle of the
    /// display that it touches.
    ///
    /// The other displays close the gap if the moved display was their only
    /// connection. During a drag, call the function on a copy of the layout from
    /// the start of the drag. The other displays then return with the moved one.
    ///
    /// The function has no effect on a display that mirrors another display.
    pub fn move_to(&mut self, key: &DisplayKey, origin: Point) {
        self.place(key, origin, ALIGNMENT_DISTANCE, |_| true);
    }

    /// Moves a display by a number of points toward a side, for example when the
    /// user presses a key. Returns whether the display moved.
    ///
    /// The display slides along the display that it touches. If a display is in
    /// the way, or if the edge ends, the display goes around the corner. It always
    /// gets nearer to the side, so each step has a visible effect. It aligns only
    /// within a half step, so a step of one point reaches each position.
    ///
    /// The other displays close a gap as in [`Self::move_to`].
    pub fn step(&mut self, key: &DisplayKey, side: Side, length: u32) -> bool {
        let Some(placement) = self.placement(key) else {
            return false;
        };
        let start = placement.origin;
        let Point { x, y } = start;
        let target = match side {
            Side::Left => Point {
                x: x.saturating_sub_unsigned(length),
                y,
            },
            Side::Right => Point {
                x: x.saturating_add_unsigned(length),
                y,
            },
            Side::Above => Point {
                x,
                y: y.saturating_sub_unsigned(length),
            },
            Side::Below => Point {
                x,
                y: y.saturating_add_unsigned(length),
            },
        };
        self.place(key, target, length / 2, |position| match side {
            Side::Left => position.x < start.x,
            Side::Right => position.x > start.x,
            Side::Above => position.y < start.y,
            Side::Below => position.y > start.y,
        })
    }

    /// Moves a display to the allowed position that is the nearest one to `origin`.
    /// Returns whether there is one.
    fn place(
        &mut self,
        key: &DisplayKey,
        origin: Point,
        alignment_distance: u32,
        is_allowed: impl Fn(Point) -> bool,
    ) -> bool {
        let mut others = self.tiles();
        let tile = self
            .index(key)
            .and_then(|index| position_of(index, &others));
        let Some(tile) = tile else {
            return false;
        };
        let main = self.main_index();
        let mut moved = others.remove(tile);
        moved.area.origin = origin;
        let mut fixed = areas(&others);
        let mut target = connection(moved.area, &fixed, &is_allowed);
        // The display can stay between two displays that only it connects. If it
        // moves away, the other displays close the gap.
        if !are_connected(&fixed)
            && target.is_none_or(|target| !is_near(origin, target, ALIGNMENT_DISTANCE))
        {
            others = join(others, main);
            fixed = areas(&others);
            target = connection(moved.area, &fixed, &is_allowed);
        }
        // A single display has no target. It stays at the position (0, 0).
        let Some(target) = target else {
            return false;
        };
        moved.area.origin = target;
        moved.area.origin = alignment(moved.area, &fixed, alignment_distance, is_allowed);
        others.push(moved);
        self.settle(others, main);
        true
    }

    /// Exchanges the positions of two displays.
    ///
    /// macOS sometimes confuses two displays of the same model after sleep. Two
    /// displays with the same size exchange their positions exactly. The function
    /// repairs the arrangement if the sizes differ.
    ///
    /// The function has no effect if one of the displays mirrors another display.
    pub fn swap(&mut self, first: &DisplayKey, second: &DisplayKey) {
        let mut tiles = self.tiles();
        let tile = |key| self.index(key).and_then(|index| position_of(index, &tiles));
        let (Some(first), Some(second)) = (tile(first), tile(second)) else {
            return;
        };
        let (first_area, second_area) = (tiles[first].area, tiles[second].area);
        // Each place gets the size of its new display first. The other displays
        // make room, so all displays keep their order.
        resize(&mut tiles, first, second_area.width, second_area.height);
        resize(&mut tiles, second, first_area.width, first_area.height);
        let main = position_of(self.main_index(), &tiles).unwrap_or_default();
        let index = tiles[first].index;
        tiles[first].index = tiles[second].index;
        tiles[second].index = index;
        // The place of the main display stays, so its new display becomes the
        // main display.
        let main = tiles[main].index;
        self.settle(tiles, main);
    }

    /// Shows the image of `source` on a display. `None` ends the mirroring and
    /// places the display on the right of the other displays.
    ///
    /// If other displays mirror the display, they mirror `source` too. The
    /// function has no effect if the source is the display itself. If `source`
    /// mirrors the display, the two displays exchange their roles.
    pub fn set_mirror(&mut self, key: &DisplayKey, source: Option<&DisplayKey>) {
        match source {
            Some(source) => self.start_mirroring(key, source),
            None => self.end_mirroring(key),
        }
    }

    fn start_mirroring(&mut self, key: &DisplayKey, source: &DisplayKey) {
        let (Some(index), Some(placement)) = (self.index(key), self.placement(source)) else {
            return;
        };
        // macOS has no chains of mirrors. Each mirror shows a display that has a
        // position of its own.
        let source = match &placement.mirrors {
            Some(visible) if visible != key => visible.clone(),
            _ => source.clone(),
        };
        let Some(source_index) = self.index(&source).filter(|other| *other != index) else {
            return;
        };
        let main = self.main_index();
        for placement in &mut self.placements {
            if &placement.key == key || placement.mirrors.as_ref() == Some(key) {
                placement.mirrors = Some(source.clone());
            }
        }
        self.placements[source_index].mirrors = None;
        let main = if main == index { source_index } else { main };
        self.settle(self.tiles(), main);
    }

    fn end_mirroring(&mut self, key: &DisplayKey) {
        let Some(index) = self.index(key) else {
            return;
        };
        if self.placements[index].mirrors.is_none() {
            return;
        }
        let main = self.main_index();
        let last = areas(&self.tiles()).into_iter().max_by_key(Rect::right);
        self.placements[index].mirrors = None;
        self.placements[index].origin = last.map_or_else(Point::default, |last| Point {
            x: last.right(),
            y: last.origin.y,
        });
        self.settle(self.tiles(), main);
    }

    /// Restores the rules. Displays that already keep the rules do not move.
    pub(crate) fn repair(&mut self) {
        self.settle(self.tiles(), self.main_index());
    }

    fn index(&self, key: &DisplayKey) -> Option<usize> {
        self.placements
            .iter()
            .position(|placement| &placement.key == key)
    }

    /// Returns the index of the main display. If no display has the position
    /// (0, 0), the first display that has a tile becomes the main display.
    fn main_index(&self) -> usize {
        self.main()
            .and_then(|key| self.index(key))
            .or_else(|| self.tiles().first().map(|tile| tile.index))
            .unwrap_or_default()
    }

    /// Returns the displays that mirror no other display.
    fn tiles(&self) -> Vec<Tile> {
        self.placements
            .iter()
            .enumerate()
            .filter(|(_, placement)| placement.mirrors.is_none())
            .map(|(index, placement)| Tile {
                index,
                area: Rect::of(placement),
            })
            .collect()
    }

    /// Takes the positions of the tiles, and restores the rules.
    fn settle(&mut self, tiles: Vec<Tile>, main: usize) {
        let tiles = join(tiles, main);
        let Some(offset) = tiles.first().map(|tile| tile.area.origin) else {
            return;
        };
        for tile in tiles {
            self.placements[tile.index].origin = tile.area.origin.minus(offset);
        }
        for index in 0..self.placements.len() {
            let source = self.placements[index].mirrors.as_ref();
            if let Some(source) = source.and_then(|source| self.placement(source)) {
                self.placements[index].origin = source.origin;
            }
        }
    }
}

impl Point {
    fn plus(self, other: Self) -> Self {
        Self {
            x: self.x.saturating_add(other.x),
            y: self.y.saturating_add(other.y),
        }
    }

    fn minus(self, other: Self) -> Self {
        Self {
            x: self.x.saturating_sub(other.x),
            y: self.y.saturating_sub(other.y),
        }
    }
}

impl Rect {
    fn of(placement: &Placement) -> Self {
        Self {
            origin: placement.origin,
            width: placement.mode.size.width,
            height: placement.mode.size.height,
        }
    }

    fn right(&self) -> i32 {
        self.origin.x.saturating_add_unsigned(self.width)
    }

    fn bottom(&self) -> i32 {
        self.origin.y.saturating_add_unsigned(self.height)
    }

    fn at(self, origin: Point) -> Self {
        Self { origin, ..self }
    }

    fn shares_columns(&self, other: &Self) -> bool {
        self.origin.x < other.right() && other.origin.x < self.right()
    }

    fn shares_rows(&self, other: &Self) -> bool {
        self.origin.y < other.bottom() && other.origin.y < self.bottom()
    }

    /// Returns whether a part of the left or the right edge touches the other
    /// area.
    fn is_beside(&self, other: &Self) -> bool {
        self.shares_rows(other)
            && (self.right() == other.origin.x || other.right() == self.origin.x)
    }

    /// Returns whether a part of an edge touches the other area. The pointer
    /// cannot pass a common corner.
    fn touches(&self, other: &Self) -> bool {
        let is_above_or_below = self.shares_columns(other)
            && (self.bottom() == other.origin.y || other.bottom() == self.origin.y);
        is_above_or_below || self.is_beside(other)
    }

    /// Returns whether the area touches one of the other areas and overlaps none.
    fn fits(&self, others: &[Self]) -> bool {
        others.iter().any(|other| self.touches(other))
            && !others
                .iter()
                .any(|other| self.shares_columns(other) && self.shares_rows(other))
    }
}

/// A display that has a position of its own, during a change of the layout.
#[derive(Clone, Copy, Debug)]
struct Tile {
    /// The index of the placement.
    index: usize,
    area: Rect,
}

fn position_of(index: usize, tiles: &[Tile]) -> Option<usize> {
    tiles.iter().position(|tile| tile.index == index)
}

fn areas(tiles: &[Tile]) -> Vec<Rect> {
    tiles.iter().map(|tile| tile.area).collect()
}

/// Changes the size of a tile, and moves the tiles on the right and below.
fn resize(tiles: &mut [Tile], position: usize, width: u32, height: u32) {
    let old = tiles[position].area;
    let new = Rect {
        width,
        height,
        ..old
    };
    for tile in &mut *tiles {
        let origin = tile.area.origin;
        let is_on_right = origin.x >= old.right();
        let is_below = origin.y >= old.bottom();
        tile.area.origin = origin.plus(Point {
            x: if is_on_right {
                new.right() - old.right()
            } else {
                0
            },
            y: if is_below {
                new.bottom() - old.bottom()
            } else {
                0
            },
        });
    }
    tiles[position].area = new;
}

/// Moves the tiles until they are connected and do not overlap. The result
/// starts with the tile that has the index `anchor`. This tile does not move.
///
/// The function places the tile with the shortest way first. A tile in a correct
/// position therefore stays there.
fn join(mut waiting: Vec<Tile>, anchor: usize) -> Vec<Tile> {
    if waiting.is_empty() {
        return waiting;
    }
    let anchor = position_of(anchor, &waiting).unwrap_or_default();
    let mut placed = vec![waiting.remove(anchor)];
    loop {
        let fixed = areas(&placed);
        let next = waiting
            .iter()
            .enumerate()
            .filter_map(|(position, tile)| {
                let target = nearest(tile.area, positions(tile.area, &fixed))?;
                Some((position, target))
            })
            .min_by_key(|(position, target)| distance(waiting[*position].area.origin, *target));
        let Some((position, target)) = next else {
            return placed;
        };
        let mut tile = waiting.remove(position);
        let way = target.minus(tile.area.origin);
        tile.area.origin = target;
        placed.push(tile);
        // If this tile moved, no other tile was in a correct position. The other
        // tiles follow, so that a group of tiles stays together.
        for tile in &mut waiting {
            tile.area.origin = tile.area.origin.plus(way);
        }
    }
}

/// Returns the allowed position nearest to an area that connects the area with all
/// other areas. Returns `None` if no position connects them.
fn connection(area: Rect, others: &[Rect], is_allowed: impl Fn(Point) -> bool) -> Option<Point> {
    let positions = positions(area, others).filter(|position| is_allowed(*position));
    nearest(
        area,
        positions.filter(|position| connects(area.at(*position), others)),
    )
}

/// Returns the allowed position within the distance at which an edge or the middle
/// of the area aligns with an area that it touches. Returns the current position if
/// there is none.
fn alignment(
    area: Rect,
    others: &[Rect],
    distance: u32,
    is_allowed: impl Fn(Point) -> bool,
) -> Point {
    let Point { x, y } = area.origin;
    let positions = others
        .iter()
        .filter(|other| area.touches(other))
        .flat_map(|other| {
            if area.is_beside(other) {
                aligned(area.height, other.origin.y, other.height).map(|y| Point { x, y })
            } else {
                aligned(area.width, other.origin.x, other.width).map(|x| Point { x, y })
            }
        })
        .filter(|position| is_near(area.origin, *position, distance) && is_allowed(*position))
        .filter(|position| {
            let area = area.at(*position);
            area.fits(others) && connects(area, others)
        });
    nearest(area, positions).unwrap_or(area.origin)
}

/// Returns the starts of a line at which its start, its middle, and its end align
/// with another line.
fn aligned(length: u32, start: i32, other_length: u32) -> [i32; 3] {
    let end = start.saturating_add_unsigned(other_length);
    let last = end.saturating_sub_unsigned(length);
    [start, start.midpoint(last), last]
}

/// Returns positions at which an area fits the other areas. The result contains
/// the nearest position for each combination of areas that the area can touch.
fn positions(area: Rect, others: &[Rect]) -> impl Iterator<Item = Point> {
    let Point { x, y } = area.origin;
    let columns = stops(x, area.width, others, |other| {
        (other.origin.x, other.right())
    });
    let rows = stops(y, area.height, others, |other| {
        (other.origin.y, other.bottom())
    });
    let mut positions = Vec::new();
    for other in others {
        for x in [
            other.origin.x.saturating_sub_unsigned(area.width),
            other.right(),
        ] {
            positions.extend(rows.iter().map(|&y| Point { x, y }));
        }
        for y in [
            other.origin.y.saturating_sub_unsigned(area.height),
            other.bottom(),
        ] {
            positions.extend(columns.iter().map(|&x| Point { x, y }));
        }
    }
    positions
        .into_iter()
        .filter(move |position| area.at(*position).fits(others))
}

/// Returns the starts of a line that slides along other lines: its own start, and
/// the starts at which it begins or ends to touch another line.
fn stops(start: i32, length: u32, others: &[Rect], line: impl Fn(&Rect) -> (i32, i32)) -> Vec<i32> {
    let mut stops = vec![start];
    for (other_start, other_end) in others.iter().map(line) {
        let before = other_start.saturating_sub_unsigned(length);
        stops.extend([before, before + 1, other_end - 1, other_end]);
    }
    stops
}

/// Returns whether the pointer can move from an area to all other areas.
fn connects(area: Rect, others: &[Rect]) -> bool {
    let mut reached = vec![area];
    let mut rest = others.to_vec();
    let mut next = 0;
    while let Some(from) = reached.get(next).copied() {
        reached.extend(rest.extract_if(.., |area| area.touches(&from)));
        next += 1;
    }
    rest.is_empty()
}

fn are_connected(areas: &[Rect]) -> bool {
    areas
        .split_first()
        .is_none_or(|(first, others)| connects(*first, others))
}

fn nearest(area: Rect, positions: impl Iterator<Item = Point>) -> Option<Point> {
    positions.min_by_key(|position| distance(area.origin, *position))
}

/// Returns the square of the distance.
fn distance(first: Point, second: Point) -> u128 {
    let square = |length: u32| u128::from(length).pow(2);
    square(first.x.abs_diff(second.x)) + square(first.y.abs_diff(second.y))
}

fn is_near(first: Point, second: Point, maximum: u32) -> bool {
    distance(first, second) <= u128::from(maximum).pow(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::tests::{display, mode, size};

    fn key(name: &str) -> DisplayKey {
        DisplayKey(name.to_owned())
    }

    fn mode_of(width: u32, height: u32) -> ModeKey {
        mode(size(width, height, 1), 60).key
    }

    /// The name, the position, and the size of a display.
    type Example = (&'static str, (i32, i32), (u32, u32));

    fn layout(displays: &[Example]) -> Layout {
        let placement = |&(name, (x, y), (width, height)): &Example| Placement {
            key: key(name),
            mode: mode_of(width, height),
            origin: Point { x, y },
            mirrors: None,
        };
        Layout {
            placements: displays.iter().map(placement).collect(),
        }
    }

    fn origins(layout: &Layout) -> Vec<(i32, i32)> {
        let origins = layout.placements.iter().map(|placement| placement.origin);
        origins.map(|origin| (origin.x, origin.y)).collect()
    }

    /// Two displays with 1000 × 600 points on both sides of the main display.
    fn row() -> Layout {
        layout(&[
            ("main", (0, 0), (1000, 600)),
            ("left", (-1000, 0), (1000, 600)),
            ("right", (1000, 0), (1000, 600)),
        ])
    }

    #[test]
    fn the_bounds_contain_all_displays() {
        let mut layout = layout(&[
            ("main", (0, 0), (1000, 600)),
            ("other", (-800, -100), (800, 500)),
        ]);
        let bounds = Rect {
            origin: Point { x: -800, y: -100 },
            width: 1800,
            height: 700,
        };
        assert_eq!(layout.bounds(), Some(bounds));
        assert_eq!(Layout::default().bounds(), None);
        layout.set_mirror(&key("other"), Some(&key("main")));
        assert_eq!(layout.bounds(), layout.area(&key("main")));
        assert_eq!(layout.area(&key("other")), layout.area(&key("main")));
    }

    /// Returns the displays with an arrangement.
    fn displays(layout: &Layout) -> Vec<Display> {
        let display = |placement: &Placement| Display {
            placement: placement.clone(),
            ..display(&placement.key.0, vec![mode(size(1000, 600, 1), 60)], 0, 0)
        };
        layout.placements.iter().map(display).collect()
    }

    #[test]
    fn a_missing_display_leaves_a_correct_arrangement() {
        let mut layout = row();
        let connected = displays(&layout);
        assert_eq!(layout.for_displays(&connected), layout);
        // The function never repairs the positions of a complete arrangement, because
        // macOS accepted them.
        layout.placements[2].origin.x = 1500;
        assert_eq!(layout.for_displays(&connected), layout);

        let layout = row().for_displays(&connected[1..]);
        assert_eq!(origins(&layout), [(0, 0), (1000, 0)]);
        assert_eq!(layout.main(), Some(&key("left")));
        assert_eq!(row().for_displays(&[]), Layout::default());
    }

    #[test]
    fn a_mirror_without_its_source_shows_its_own_image() {
        let mut layout = row();
        for name in ["left", "right"] {
            layout.set_mirror(&key(name), Some(&key("main")));
        }
        let connected = displays(&layout);
        let [_, left, right] = &connected[..] else {
            panic!("the row has three displays");
        };
        let rest = layout.for_displays(&[right.clone(), left.clone()]);
        assert_eq!(rest.main(), Some(&key("right")));
        assert_ne!(rest.area(&key("left")), rest.area(&key("right")));
        assert!(rest.placements.iter().all(|one| one.mirrors.is_none()));
        // The source is still there.
        let rest = layout.for_displays(&connected[..2]);
        assert_eq!(rest.placements, layout.placements[..2]);
    }

    #[test]
    fn the_order_of_the_displays_does_not_change_the_arrangement() {
        let layout = row();
        let mut connected = displays(&layout);
        connected.rotate_left(1);
        assert!(layout.matches(&connected));
        assert!(layout.is_current(&connected));
        // Another display does not change the positions of the others.
        let part = layout.for_displays(&connected[..2]);
        assert!(!layout.matches(&connected[..2]));
        assert!(!layout.is_current(&connected[..2]));
        assert!(!part.matches(&connected));
        connected[0].placement.origin.y = 1;
        assert!(!layout.is_current(&connected));
    }

    #[test]
    fn displays_follow_the_edge_of_a_display_with_a_new_size() {
        let mut layout = layout(&[
            ("main", (0, 0), (1000, 600)),
            ("right", (1000, 100), (1000, 600)),
            ("below", (200, 600), (1000, 600)),
            ("left", (-1000, 50), (1000, 600)),
        ]);
        layout.set_mode(&key("main"), mode_of(1500, 900));
        assert_eq!(
            origins(&layout),
            [(0, 0), (1500, 100), (200, 900), (-1000, 50)]
        );
        // The display on the left grows, and the main display keeps its position.
        layout.set_mode(&key("left"), mode_of(1200, 600));
        assert_eq!(origins(&layout)[..2], [(0, 0), (1500, 100)]);
        assert_eq!(origins(&layout)[3], (-1200, 50));
    }

    #[test]
    fn a_new_main_display_keeps_the_arrangement() {
        let mut layout = row();
        layout.set_main(&key("right"));
        assert_eq!(layout.main(), Some(&key("right")));
        assert_eq!(origins(&layout), [(-1000, 0), (-2000, 0), (0, 0)]);
    }

    #[test]
    fn a_moved_display_snaps_to_an_edge() {
        let mut layout = layout(&[
            ("main", (0, 0), (1000, 600)),
            ("other", (1000, 0), (800, 400)),
        ]);
        let mut moved_to = |x, y| {
            layout.move_to(&key("other"), Point { x, y });
            origins(&layout)[1]
        };
        // A gap closes, and an overlap ends at the nearest edge.
        assert_eq!(moved_to(1300, 300), (1000, 300));
        assert_eq!(moved_to(100, 500), (100, 600));
        assert_eq!(moved_to(-700, 300), (-800, 300));
        // A display in a diagonal direction still shares a part of an edge.
        assert_eq!(moved_to(1500, 900), (1000, 599));
        // The tops, the middles, and the bottoms align.
        assert_eq!(moved_to(1010, 30), (1000, 0));
        assert_eq!(moved_to(990, 110), (1000, 100));
        assert_eq!(moved_to(1000, 180), (1000, 200));
        assert_eq!(moved_to(130, -390), (100, -400));
    }

    #[test]
    fn the_other_displays_move_if_the_main_display_moves() {
        let mut layout = layout(&[
            ("main", (0, 0), (1000, 600)),
            ("other", (1000, 0), (800, 600)),
        ]);
        layout.move_to(&key("main"), Point { x: 1800, y: 0 });
        assert_eq!(origins(&layout), [(0, 0), (-800, 0)]);
        assert_eq!(layout.main(), Some(&key("main")));
    }

    #[test]
    fn displays_close_the_gap_of_a_moved_display() {
        let mut layout = layout(&[
            ("left", (0, 0), (1000, 600)),
            ("middle", (1000, 0), (1000, 600)),
            ("right", (2000, 0), (1000, 600)),
        ]);
        let start = layout.clone();
        layout.move_to(&key("middle"), Point { x: 1010, y: 200 });
        assert_eq!(origins(&layout), [(0, 0), (1000, 200), (2000, 0)]);
        layout.move_to(&key("middle"), Point { x: 2500, y: 0 });
        assert_eq!(origins(&layout), [(0, 0), (2000, 0), (1000, 0)]);
        // A drag that returns to its start changes nothing.
        let mut layout = start.clone();
        layout.move_to(&key("middle"), Point { x: 1000, y: 0 });
        assert_eq!(layout, start);
    }

    /// Moves the second of two displays, and returns its position.
    fn step(start: (i32, i32), side: Side, length: u32) -> Option<(i32, i32)> {
        let mut layout = layout(&[("main", (0, 0), (1000, 600)), ("other", start, (800, 400))]);
        let before = layout.clone();
        let is_moved = layout.step(&key("other"), side, length);
        assert_rules(&layout, "a step");
        assert_eq!(is_moved, layout != before);
        is_moved.then(|| origins(&layout)[1])
    }

    #[test]
    fn a_step_moves_a_display_along_an_edge() {
        assert_eq!(step((1000, 0), Side::Below, 20), Some((1000, 20)));
        assert_eq!(step((1000, 0), Side::Above, 20), Some((1000, -20)));
        assert_eq!(step((300, 600), Side::Left, 20), Some((280, 600)));
        // The middles align if they are nearer than a half step.
        assert_eq!(step((1000, 75), Side::Below, 20), Some((1000, 100)));
        // A small step reaches each position, also next to an aligned one.
        assert_eq!(step((1000, 75), Side::Below, 1), Some((1000, 76)));
        assert_eq!(step((1000, 100), Side::Below, 1), Some((1000, 101)));
    }

    #[test]
    fn a_step_goes_around_a_display() {
        // The other display is in the way, or its edge ends.
        assert_eq!(step((1000, 0), Side::Left, 20), Some((980, -400)));
        assert_eq!(step((1000, 200), Side::Left, 20), Some((980, 600)));
        assert_eq!(step((1000, 599), Side::Below, 1), Some((999, 600)));
        // No position on this side touches the other display.
        assert_eq!(step((1000, 0), Side::Right, 20), None);
        assert_eq!(step((100, -400), Side::Above, 20), None);
    }

    #[test]
    fn a_step_out_of_a_row_closes_the_gap() {
        let mut layout = layout(&[
            ("left", (0, 0), (1000, 600)),
            ("middle", (1000, 0), (1000, 600)),
            ("right", (2000, 0), (1000, 600)),
        ]);
        assert!(layout.step(&key("middle"), Side::Below, 20));
        assert_eq!(origins(&layout), [(0, 0), (1000, 20), (2000, 0)]);
        assert!(layout.step(&key("middle"), Side::Left, 20));
        assert_eq!(origins(&layout), [(0, 0), (980, 600), (1000, 0)]);
    }

    #[test]
    fn some_displays_cannot_step() {
        let mut layout = row();
        layout.set_mirror(&key("right"), Some(&key("main")));
        let before = layout.clone();
        for name in ["right", "unknown"] {
            assert!(!layout.step(&key(name), Side::Below, 20));
        }
        assert_eq!(layout, before);
        let mut single = self::layout(&[("main", (0, 0), (1000, 600))]);
        assert!(!single.step(&key("main"), Side::Below, 20));
    }

    #[test]
    fn equal_displays_exchange_their_positions_exactly() {
        let mut layout = row();
        layout.placements[2].origin.y = 77;
        layout.swap(&key("left"), &key("right"));
        assert_eq!(origins(&layout), [(0, 0), (1000, 77), (-1000, 0)]);
        layout.swap(&key("main"), &key("right"));
        assert_eq!(layout.main(), Some(&key("right")));
        assert_eq!(origins(&layout), [(-1000, 0), (1000, 77), (0, 0)]);
    }

    #[test]
    fn different_displays_keep_their_order_after_an_exchange() {
        let mut layout = layout(&[
            ("main", (0, 0), (1000, 600)),
            ("large", (1000, 0), (3000, 2000)),
            ("last", (4000, 0), (1000, 600)),
        ]);
        layout.swap(&key("main"), &key("large"));
        assert_eq!(layout.main(), Some(&key("large")));
        assert_eq!(origins(&layout), [(3000, 0), (0, 0), (4000, 0)]);
    }

    #[test]
    fn a_mirror_has_the_position_of_its_source() {
        let mut layout = row();
        // The main display moves to its source, and the last display closes the
        // gap.
        layout.set_mirror(&key("main"), Some(&key("left")));
        assert_eq!(layout.main(), Some(&key("left")));
        assert_eq!(origins(&layout), [(0, 0), (0, 0), (1000, 0)]);
        // A mirror is not a source. The display mirrors the source of the mirror.
        layout.set_mirror(&key("right"), Some(&key("main")));
        assert_eq!(layout.placements[2].mirrors, Some(key("left")));
        assert_eq!(origins(&layout), [(0, 0); 3]);
        layout.set_mirror(&key("right"), None);
        assert_eq!(layout.placements[2].mirrors, None);
        assert_eq!(origins(&layout), [(0, 0), (0, 0), (1000, 0)]);
    }

    #[test]
    fn mirrors_follow_a_display_to_its_source() {
        let mut layout = row();
        layout.set_mirror(&key("right"), Some(&key("left")));
        layout.set_mirror(&key("left"), Some(&key("main")));
        for placement in &layout.placements[1..] {
            assert_eq!(placement.mirrors, Some(key("main")));
        }
        // The source and its mirror exchange their roles.
        layout.set_mirror(&key("main"), Some(&key("right")));
        assert_eq!(layout.main(), Some(&key("right")));
        assert_eq!(layout.placements[0].mirrors, Some(key("right")));
        assert_eq!(layout.placements[1].mirrors, Some(key("right")));
    }

    #[test]
    fn some_changes_have_no_effect() {
        let mut layout = row();
        layout.set_mirror(&key("right"), Some(&key("main")));
        let before = layout.clone();
        let [main, right, unknown] = ["main", "right", "unknown"].map(key);
        layout.set_mirror(&main, Some(&main));
        layout.set_mirror(&main, None);
        layout.set_mirror(&main, Some(&unknown));
        layout.set_mode(&unknown, mode_of(500, 500));
        layout.set_main(&unknown);
        // The main display is the source of the mirror.
        layout.set_main(&right);
        layout.move_to(&right, Point { x: 5000, y: 0 });
        layout.move_to(&unknown, Point { x: 5000, y: 0 });
        layout.swap(&right, &key("left"));
        layout.swap(&main, &main);
        assert_eq!(layout, before);
        let mut single = self::layout(&[("main", (0, 0), (1000, 600))]);
        single.move_to(&main, Point { x: 300, y: 300 });
        assert_eq!(origins(&single), [(0, 0)]);
    }

    /// A small generator of random numbers (xorshift).
    struct Random(u64);

    impl Random {
        fn below(&mut self, limit: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 16) as usize % limit
        }

        fn point(&mut self) -> Point {
            const RANGE: usize = 12_000;
            let mut coordinate = || self.below(RANGE) as i32 - RANGE as i32 / 2;
            Point {
                x: coordinate(),
                y: coordinate(),
            }
        }

        fn mode(&mut self) -> ModeKey {
            const SIZES: [(u32, u32); 6] = [
                (3840, 2160),
                (1920, 1080),
                (1080, 1920),
                (1512, 982),
                (2560, 1440),
                (641, 401),
            ];
            let (width, height) = SIZES[self.below(SIZES.len())];
            mode_of(width, height)
        }
    }

    /// Checks the rules without the functions of the module.
    fn assert_rules(layout: &Layout, context: &str) {
        let placements = &layout.placements;
        let visible: Vec<_> = placements
            .iter()
            .filter(|placement| placement.mirrors.is_none())
            .collect();
        let main = |placement: &&&Placement| placement.origin == Point::default();
        assert_eq!(visible.iter().filter(main).count(), 1, "{context}");
        for mirror in placements {
            if let Some(source) = &mirror.mirrors {
                let source = visible.iter().find(|placement| &placement.key == source);
                let origin = source.map(|source| source.origin);
                assert_eq!(origin, Some(mirror.origin), "{context}");
            }
        }
        // The common length is negative if there is a gap.
        let common = |first: &Placement, second: &Placement| {
            let length = |start: fn(&Placement) -> i32, size: fn(&Placement) -> u32| {
                let end = |placement| start(placement) + size(placement) as i32;
                end(first).min(end(second)) - start(first).max(start(second))
            };
            (
                length(|area| area.origin.x, |area| area.mode.size.width),
                length(|area| area.origin.y, |area| area.mode.size.height),
            )
        };
        let mut reached = vec![0];
        let mut next = 0;
        while let Some(&from) = reached.get(next) {
            for to in 0..visible.len() {
                let (width, height) = common(visible[from], visible[to]);
                assert!(from == to || width <= 0 || height <= 0, "{context}");
                let has_edge = width.min(height) == 0 && width.max(height) > 0;
                if has_edge && !reached.contains(&to) {
                    reached.push(to);
                }
            }
            next += 1;
        }
        assert_eq!(reached.len(), visible.len(), "{context}");
    }

    #[test]
    fn each_change_keeps_the_rules() {
        const LAYOUTS: u64 = 300;
        const CHANGES: usize = 30;
        const MAXIMUM_DISPLAYS: usize = 6;
        for seed in 1..=LAYOUTS {
            let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let count = 1 + random.below(MAXIMUM_DISPLAYS);
            let keys: Vec<_> = (0..count).map(|index| key(&index.to_string())).collect();
            let mut layout = Layout {
                placements: keys
                    .iter()
                    .map(|key| Placement {
                        key: key.clone(),
                        mode: random.mode(),
                        origin: random.point(),
                        mirrors: None,
                    })
                    .collect(),
            };
            layout.repair();
            assert_rules(&layout, &format!("the start of layout {seed}"));
            for change in 0..CHANGES {
                let before = layout.clone();
                let key = &keys[random.below(count)];
                let other = &keys[random.below(count)];
                let kind = random.below(7);
                match kind {
                    0 => layout.set_mode(key, random.mode()),
                    1 => layout.set_main(key),
                    2 => layout.move_to(key, random.point()),
                    3 => layout.swap(key, other),
                    4 => layout.set_mirror(key, Some(other)),
                    5 => {
                        const SIDES: [Side; 4] =
                            [Side::Left, Side::Right, Side::Above, Side::Below];
                        let is_moved = layout.step(key, SIDES[random.below(4)], 20);
                        assert_eq!(is_moved, layout != before, "layout {seed}: {before:?}");
                    }
                    _ => layout.set_mirror(key, None),
                }
                let context = format!("change {change} (kind {kind}) of layout {seed}: {before:?}");
                assert_rules(&layout, &context);
                // A layout that keeps the rules does not change.
                let mut repaired = layout.clone();
                repaired.repair();
                assert_eq!(repaired, layout, "{context}");
            }
        }
    }

    #[test]
    fn no_other_position_is_nearer() {
        const LAYOUTS: u64 = 200;
        /// The areas are small, so the test can try each position.
        const GRID: i32 = 24;
        for seed in 1..=LAYOUTS {
            let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut coordinate = |limit| random.below(limit) as i32;
            let tiles: Vec<_> = (0..4)
                .map(|index| Tile {
                    index,
                    area: Rect {
                        origin: Point {
                            x: coordinate(16) - 8,
                            y: coordinate(16) - 8,
                        },
                        width: coordinate(5) as u32 + 1,
                        height: coordinate(5) as u32 + 1,
                    },
                })
                .collect();
            let mut others = areas(&join(tiles, 0));
            let area = others.remove(coordinate(4) as usize);
            let moved = area.at(Point {
                x: coordinate(16) - 8,
                y: coordinate(16) - 8,
            });
            let grid = (-GRID..GRID).flat_map(|x| (-GRID..GRID).map(move |y| Point { x, y }));
            let expected = grid
                .filter(|position| {
                    let area = moved.at(*position);
                    area.fits(&others) && connects(area, &others)
                })
                .map(|position| distance(moved.origin, position))
                .min();
            let found = connection(moved, &others, |_| true);
            let found = found.map(|position| distance(moved.origin, position));
            assert_eq!(found, expected, "{moved:?} {others:?}");
        }
    }

    #[test]
    fn a_distant_position_is_valid() {
        let mut layout = row();
        for (x, y) in [(i32::MAX, i32::MIN), (i32::MIN, i32::MAX)] {
            layout.move_to(&key("left"), Point { x, y });
            assert_rules(&layout, "a distant position");
        }
    }
}
