//! A Mac and displays that exist only in the tests and in the pictures of the
//! documentation.

use std::{
    any::Any,
    cell::RefCell,
    rc::{Rc, Weak},
    sync::mpsc::{Receiver, channel},
};

use futures_channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::{App, AppContext as _, Entity};
use narabe_core::{
    Desk, DesktopSize, Display, DisplayKey, Layout, LengthUnit, Mode, ModeKey, PhysicalSize,
    Placement, Point, RefreshRate,
};
use narabe_macos::{BrightnessMethod, Error, KeyPress, Lifetime, Shortcut};

use crate::{
    brightness::{Command, LastChange, Reading, Worker},
    desktop::Desktop,
    settings::{self, Settings},
    system::System,
};

/// The keys of the displays.
pub const BUILT_IN: &str = "built-in";
pub const LEFT: &str = "left";
pub const RIGHT: &str = "right";

/// The state of the fake Mac. The test changes it.
#[derive(Debug)]
pub struct MacState {
    pub displays: Vec<Display>,
    /// The arrangements that the app requested.
    pub requests: Vec<(Layout, Lifetime)>,
    /// The error of the next requests.
    pub error: Option<Error>,
    /// The only arrangement that macOS rejects.
    pub rejected: Option<Layout>,
    /// The error of the next readings of the displays.
    pub reading_error: Option<Error>,
    /// Changes the displays after each request. macOS can select another mode than
    /// the app requested, for example for a display in a mirroring set.
    pub adjustment: Option<fn(&mut Vec<Display>)>,
    /// The arrangement that macOS keeps after the app quits.
    pub permanent: Layout,
    /// The number of calls that restore this arrangement.
    pub restorations: usize,
    /// Whether these calls have an effect.
    pub can_restore: bool,
    /// The unit in the region of the user.
    pub length_unit: LengthUnit,
    /// The active shortcuts from the System Settings.
    pub system_shortcuts: Result<Vec<Shortcut>, Error>,
    /// Whether macOS reports the pressed keys.
    pub can_record: bool,
    /// The current recording of the keys.
    recording: Weak<UnboundedSender<KeyPress>>,
}

/// A handle to the fake Mac. All copies share one state.
#[derive(Clone, Debug)]
pub struct FakeMac {
    pub state: Rc<RefCell<MacState>>,
    commands: Rc<RefCell<Option<Receiver<Command>>>>,
}

impl System for FakeMac {
    fn displays(&self) -> Result<Vec<Display>, Error> {
        let state = self.state.borrow();
        match &state.reading_error {
            Some(error) => Err(error.clone()),
            None => Ok(state.displays.clone()),
        }
    }

    fn arrange(&self, layout: &Layout, _: &[Display], lifetime: Lifetime) -> Result<(), Error> {
        let mut state = self.state.borrow_mut();
        if let Some(error) = &state.error {
            return Err(error.clone());
        }
        if state.rejected.as_ref() == Some(layout) {
            return Err(Error::Arrangement(1_001));
        }
        // One missing display makes the complete arrangement invalid, as in macOS.
        for Placement { key, mode, .. } in &layout.placements {
            let mut displays = state.displays.iter();
            let display = displays.find(|display| display.key == *key);
            let display = display.ok_or(Error::NotConnected)?;
            if !display.modes.iter().any(|other| other.key == *mode) {
                return Err(Error::NoMode(mode.size.to_string()));
            }
        }
        state.requests.push((layout.clone(), lifetime));
        state.apply(layout);
        if let Some(adjust) = state.adjustment {
            adjust(&mut state.displays);
        }
        if lifetime == Lifetime::Permanent {
            state.permanent = Layout::of(&state.displays);
        }
        Ok(())
    }

    fn restore_permanent_arrangement(&self) {
        let mut state = self.state.borrow_mut();
        state.restorations += 1;
        if state.can_restore {
            let permanent = state.permanent.clone();
            state.apply(&permanent);
        }
    }

    fn length_unit(&self) -> LengthUnit {
        self.state.borrow().length_unit
    }

    fn system_shortcuts(&self) -> Result<Vec<Shortcut>, Error> {
        self.state.borrow().system_shortcuts.clone()
    }

    fn record_keys(&self, keys: UnboundedSender<KeyPress>) -> Result<Box<dyn Any>, Error> {
        let mut state = self.state.borrow_mut();
        if !state.can_record {
            return Err(Error::KeyMonitor);
        }
        let recording = Rc::new(keys);
        state.recording = Rc::downgrade(&recording);
        Ok(Box::new(recording))
    }
}

impl MacState {
    fn apply(&mut self, layout: &Layout) {
        for display in &mut self.displays {
            if let Some(placement) = layout.placement(&display.key) {
                display.placement = placement.clone();
            }
        }
    }

    /// Disconnects a display. The others close the gap.
    pub fn disconnect(&mut self, name: &str) {
        let layout = Layout::of(&self.displays);
        self.displays.retain(|display| display.key != key(name));
        self.apply(&layout.for_displays(&self.displays));
    }
}

impl FakeMac {
    pub fn new(displays: Vec<Display>) -> Self {
        Self {
            state: Rc::new(RefCell::new(MacState {
                permanent: Layout::of(&displays),
                displays,
                requests: Vec::new(),
                error: None,
                rejected: None,
                reading_error: None,
                adjustment: None,
                restorations: 0,
                can_restore: true,
                length_unit: LengthUnit::Inches,
                system_shortcuts: Ok(Vec::new()),
                can_record: true,
                recording: Weak::new(),
            })),
            commands: Rc::default(),
        }
    }

    /// Creates the state of the app on this Mac. The sender reports the
    /// brightness, as the thread does in the app.
    pub fn desktop(&self, cx: &mut App) -> (Entity<Desktop>, UnboundedSender<Vec<Reading>>) {
        let (commands, receiver) = channel();
        *self.commands.borrow_mut() = Some(receiver);
        let (sender, readings) = unbounded();
        let system = Box::new(self.clone());
        let desktop = cx.new(|cx| Desktop::new(system, Worker::from(commands), readings, cx));
        Desktop::share(desktop.clone(), cx);
        (desktop, sender)
    }

    /// Presses a key. Returns whether a recording gets it, and not the menus.
    pub fn press(&self, press: KeyPress) -> bool {
        let recording = self.state.borrow().recording.upgrade();
        recording.is_some_and(|keys| keys.unbounded_send(press).is_ok())
    }

    /// Returns the commands for the thread since the last call.
    pub fn commands(&self) -> Vec<Command> {
        let commands = self.commands.borrow();
        commands.iter().flat_map(Receiver::try_iter).collect()
    }
}

pub fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_owned())
}

/// Returns a mode. `scale` is the number of pixels for each point.
fn mode((width, height): (u32, u32), scale: u32, hertz: u32) -> ModeKey {
    ModeKey {
        size: DesktopSize {
            width,
            height,
            pixel_width: width * scale,
            pixel_height: height * scale,
        },
        refresh_rate: RefreshRate(hertz * 1_000),
    }
}

fn modes(sizes: &[((u32, u32), u32)], rates: &[u32], native: (u32, u32)) -> Vec<Mode> {
    let keys = sizes
        .iter()
        .flat_map(|(size, scale)| rates.iter().map(|rate| mode(*size, *scale, *rate)));
    keys.map(|key| Mode {
        key,
        is_native: (key.size.pixel_width, key.size.pixel_height) == native,
    })
    .collect()
}

/// Returns the display of a MacBook Pro with 14 inches.
pub fn built_in() -> Display {
    let sizes = [
        ((1_024, 665), 2),
        ((1_147, 745), 2),
        ((1_352, 878), 2),
        ((1_512, 982), 2),
        ((1_800, 1_169), 2),
        ((1_280, 800), 2),
        ((1_512, 982), 1),
    ];
    Display {
        id: 1,
        key: key(BUILT_IN),
        name: "Built-in Liquid Retina XDR Display".to_owned(),
        is_builtin: true,
        physical_size: Some(PhysicalSize {
            width: 302.,
            height: 196.,
        }),
        modes: modes(&sizes, &[120, 60, 50], (3_024, 1_964)),
        placement: Placement {
            key: key(BUILT_IN),
            mode: mode((1_512, 982), 2, 120),
            origin: Point::default(),
            mirrors: None,
        },
    }
}

/// Returns a 4K display with 27 inches.
pub fn external(id: u32, name: &str, origin: Point) -> Display {
    let sizes = [
        ((1_280, 720), 2),
        ((1_600, 900), 2),
        ((1_920, 1_080), 2),
        ((2_304, 1_296), 2),
        ((2_560, 1_440), 2),
        ((3_008, 1_692), 2),
        ((3_840, 2_160), 1),
        ((1_024, 768), 1),
        ((1_920, 1_080), 1),
    ];
    Display {
        id,
        key: key(name),
        name: "Aoba 27U".to_owned(),
        is_builtin: false,
        physical_size: Some(PhysicalSize {
            width: 598.,
            height: 341.,
        }),
        modes: modes(&sizes, &[60, 50, 30], (3_840, 2_160)),
        placement: Placement {
            key: key(name),
            mode: mode((1_920, 1_080), 2, 60),
            origin,
            mirrors: None,
        },
    }
}

/// Returns two displays of the same model side by side, and a MacBook on their
/// right. The left display is the main display.
pub fn displays() -> Vec<Display> {
    let mut built_in = built_in();
    built_in.placement.origin = Point { x: 3_840, y: 98 };
    vec![
        external(2, LEFT, Point::default()),
        external(3, RIGHT, Point { x: 1_920, y: 0 }),
        built_in,
    ]
}

/// Returns the brightness of [`displays`]. Each display uses another method.
pub fn readings() -> Vec<Reading> {
    let reading = |name, method, level| Reading {
        key: key(name),
        method,
        level: Some(level),
        last_change: LastChange::Accepted,
        // The reading is newer than each request.
        changes: u64::MAX,
    };
    vec![
        reading(LEFT, BrightnessMethod::Command, 0.65),
        reading(RIGHT, BrightnessMethod::Image, 0.8),
        reading(BUILT_IN, BrightnessMethod::System, 0.75),
    ]
}

/// Returns two desks for the displays. The first one is the arrangement of
/// [`displays`].
pub fn desks() -> Vec<Desk> {
    let desk = |id, name: &str, displays: &[Display]| Desk {
        id,
        name: name.to_owned(),
        layout: Layout::of(displays),
        brightness: Vec::new(),
        is_automatic: id == 1,
        shortcut: None,
    };
    let current = displays();
    let mut reading = current.clone();
    for display in reading.iter_mut().filter(|display| !display.is_builtin) {
        display.placement.mode = mode((1_600, 900), 2, 60);
    }
    reading[1].placement.origin.x = 1_600;
    reading[2].placement.origin.x = 3_200;
    let mut desks = vec![desk(1, "Studio", &current), desk(2, "Reading", &reading)];
    desks[0].shortcut = Some("⌃⌥⌘1".to_owned());
    desks
}

/// Returns settings with desks, for the pictures of the documentation.
pub fn settings() -> Settings {
    let labels = narabe_core::labels(&displays());
    let mut settings = Settings {
        desks: desks(),
        display_names: displays()
            .into_iter()
            .map(|display| display.key)
            .zip(labels)
            .collect(),
        knows_icon: true,
        ..Settings::default()
    };
    let shortcuts = [
        (settings::Command::MatchTextSizes, "⌃⌥⌘M"),
        (settings::Command::LargerText, "⌃⌥⌘="),
        (settings::Command::SmallerText, "⌃⌥⌘-"),
    ];
    settings.shortcuts = shortcuts
        .map(|(command, text)| (command, text.to_owned()))
        .into();
    settings
}
