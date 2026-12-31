//! The thread that talks to the displays about their brightness.
//!
//! An external display needs up to a few hundred milliseconds for each answer.
//! The user interface must not wait for it. While the user moves a slider, the
//! thread sends only the newest value.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::{Duration, Instant},
};

use futures_channel::mpsc::UnboundedSender;
use narabe_core::{Display, DisplayBrightness, DisplayKey};
use narabe_macos::{BrightnessMethod, Error};

use crate::system::Dimmer;

/// The shortest time between two searches for the method of a display. A display
/// that does not answer blocks the thread for about half a second.
const SEARCH_INTERVAL: Duration = Duration::from_secs(5);

/// The brightness of a display.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub key: DisplayKey,
    pub method: BrightnessMethod,
    /// The brightness from 0 to 1. `None` means that the display does not answer.
    pub level: Option<f32>,
    /// Whether the display accepted the last change.
    pub accepts_changes: bool,
    /// The number of changes for all displays that the thread received before the
    /// reading. A reading with a smaller number than the last request is too old.
    pub changes: u64,
}

/// A command for the thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Uses these displays from now on, and reads their brightness.
    Connect(Vec<Display>),
    /// Reads the brightness again. The user can change it with the keyboard. The
    /// thread also searches for the method again if a display did not answer.
    Read,
    /// Reads the color profiles again, and darkens the images again. macOS removes
    /// the change of an image when the Mac wakes up, when a display connects, and
    /// when a display gets another color profile.
    Restore,
    Change(DisplayBrightness),
}

/// Sends commands to the thread. The thread ends when this value is dropped.
pub struct Worker {
    commands: Sender<Command>,
}

/// Sends the commands to another receiver than the thread, for example in a test.
impl From<Sender<Command>> for Worker {
    fn from(commands: Sender<Command>) -> Self {
        Self { commands }
    }
}

impl Worker {
    /// Starts the thread. `connect` finds the control of a display.
    pub fn start<D: Dimmer + 'static>(
        connect: impl Fn(&Display) -> D + Send + 'static,
        readings: UnboundedSender<Vec<Reading>>,
    ) -> Self {
        let (commands, receiver) = channel();
        let result = thread::Builder::new()
            .name("brightness".to_owned())
            .spawn(move || run(&connect, &receiver, &readings, SEARCH_INTERVAL));
        if let Err(error) = result {
            log::error!("Cannot start the thread for the brightness: {error}");
        }
        Self { commands }
    }

    pub fn connect(&self, displays: Vec<Display>) {
        self.send(Command::Connect(displays));
    }

    pub fn read(&self) {
        self.send(Command::Read);
    }

    pub fn restore(&self) {
        self.send(Command::Restore);
    }

    pub fn change(&self, key: DisplayKey, level: f32) {
        self.send(Command::Change(DisplayBrightness { key, level }));
    }

    fn send(&self, command: Command) {
        // The thread ends only if it could not start, which is in the log.
        let _ = self.commands.send(command);
    }
}

/// The connection to a display.
struct Control<D> {
    display: Display,
    dimmer: D,
    /// The time of the last search for the method.
    searched_at: Instant,
    /// Whether the display did not answer, or rejected the last change.
    has_failed: bool,
}

impl<D: Dimmer> Control<D> {
    fn new(display: Display, connect: &impl Fn(&Display) -> D) -> Self {
        let dimmer = connect(&display);
        if dimmer.method() != BrightnessMethod::Image {
            dimmer.restore_image();
        }
        Self {
            display,
            dimmer,
            searched_at: Instant::now(),
            has_failed: false,
        }
    }

    /// Searches for the method again if the last result is uncertain. An external
    /// display can be too slow for an answer after it wakes up.
    ///
    /// Returns whether the function searched.
    fn search_again(&mut self, connect: &impl Fn(&Display) -> D, interval: Duration) -> bool {
        let is_uncertain = match self.dimmer.method() {
            BrightnessMethod::System => false,
            BrightnessMethod::Command => self.has_failed,
            BrightnessMethod::Image => !self.display.is_builtin,
        };
        let has_to_search = is_uncertain && self.searched_at.elapsed() >= interval;
        if has_to_search {
            *self = Self::new(self.display.clone(), connect);
        }
        has_to_search
    }

    fn level(&mut self) -> Option<f32> {
        let level = self.dimmer.level().ok();
        self.has_failed |= level.is_none();
        level
    }

    fn set_level(&mut self, level: f32) -> Result<(), Error> {
        let result = self.dimmer.set_level(level);
        self.has_failed = result.is_err();
        result
    }
}

fn run<D: Dimmer>(
    connect: &impl Fn(&Display) -> D,
    commands: &Receiver<Command>,
    readings: &UnboundedSender<Vec<Reading>>,
    search_interval: Duration,
) {
    let mut controls: BTreeMap<DisplayKey, Control<D>> = BTreeMap::new();
    let mut received_changes = 0;
    while let Ok(command) = commands.recv() {
        let mut displays = None;
        let mut has_to_read = false;
        let mut has_to_search = false;
        let mut has_to_restore = false;
        let mut changes = BTreeMap::new();
        for command in std::iter::once(command).chain(commands.try_iter()) {
            match command {
                Command::Connect(connected) => displays = Some(connected),
                Command::Read => {
                    has_to_read = true;
                    has_to_search = true;
                }
                Command::Restore => has_to_restore = true,
                Command::Change(DisplayBrightness { key, level }) => {
                    changes.insert(key, level);
                    received_changes += 1;
                }
            }
        }
        if let Some(displays) = displays {
            // The control belongs to the identifier. A display that reconnects can
            // get another identifier.
            controls.retain(|key, control| {
                let mut displays = displays.iter();
                displays.any(|display| display.key == *key && display.id == control.display.id)
            });
            for display in displays {
                controls
                    .entry(display.key.clone())
                    .or_insert_with(|| Control::new(display, connect));
            }
            has_to_read = true;
        }
        if has_to_search {
            for control in controls.values_mut() {
                control.search_again(connect, search_interval);
            }
        }
        if has_to_restore {
            let mut images = controls
                .values()
                .filter(|control| control.dimmer.method() == BrightnessMethod::Image);
            // One call affects the images of all displays.
            if let Some(control) = images.next() {
                control.dimmer.reset_images();
            }
            for (key, control) in &mut controls {
                if !changes.contains_key(key) {
                    restore(key, &mut control.dimmer);
                }
            }
        }
        let mut rejected = BTreeSet::new();
        for (key, level) in changes {
            let control = controls.get_mut(&key);
            let result = control.map(|control| control.set_level(level));
            if let Some(Err(error)) = result {
                log::warn!("Cannot change the brightness of {}: {error}", key.0);
                rejected.insert(key);
                // The slider must return to the real value.
                has_to_read = true;
            }
        }
        if has_to_read {
            let values = controls.iter_mut().map(|(key, control)| {
                let mut level = control.level();
                // The connection can end without a report of macOS.
                if level.is_none()
                    && has_to_search
                    && control.search_again(connect, search_interval)
                {
                    level = control.level();
                }
                Reading {
                    key: key.clone(),
                    method: control.dimmer.method(),
                    level,
                    accepts_changes: !rejected.contains(key),
                    changes: received_changes,
                }
            });
            if readings.unbounded_send(values.collect()).is_err() {
                return;
            }
        }
    }
}

/// Darkens the image of a display again. The other methods change the display
/// itself, which keeps its value.
fn restore(key: &DisplayKey, dimmer: &mut impl Dimmer) {
    if dimmer.method() != BrightnessMethod::Image {
        return;
    }
    let result = dimmer.level().and_then(|level| dimmer.set_level(level));
    if let Err(error) = result {
        log::warn!("Cannot darken the image of {} again: {error}", key.0);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    use futures_channel::mpsc::{UnboundedReceiver, unbounded};

    use super::*;
    use crate::fixtures;

    /// The values that the thread sent to the displays.
    type Log = Arc<Mutex<Vec<f32>>>;

    struct FakeDimmer {
        method: BrightnessMethod,
        level: f32,
        answers: bool,
        accepts_changes: bool,
        log: Log,
        /// The number of images that the thread restored.
        restorations: Arc<AtomicUsize>,
        /// The number of values in the log when the thread read the color profiles.
        resets: Arc<Mutex<Vec<usize>>>,
    }

    impl Default for FakeDimmer {
        fn default() -> Self {
            Self {
                method: BrightnessMethod::Image,
                level: 0.8,
                answers: true,
                accepts_changes: true,
                log: Log::default(),
                restorations: Arc::default(),
                resets: Arc::default(),
            }
        }
    }

    impl Dimmer for FakeDimmer {
        fn method(&self) -> BrightnessMethod {
            self.method
        }

        fn level(&mut self) -> Result<f32, Error> {
            self.answers.then_some(self.level).ok_or(Error::Brightness)
        }

        fn set_level(&mut self, level: f32) -> Result<(), Error> {
            if !self.accepts_changes {
                return Err(Error::Brightness);
            }
            self.level = level;
            self.log.lock().unwrap().push(level);
            Ok(())
        }

        fn restore_image(&self) {
            self.restorations.fetch_add(1, Ordering::Relaxed);
        }

        fn reset_images(&self) {
            let count = self.log.lock().unwrap().len();
            self.resets.lock().unwrap().push(count);
        }
    }

    /// Runs the commands on a display with the brightness 0.8. Returns the values
    /// that the display got, and the last reading.
    fn run_commands(
        method: BrightnessMethod,
        accepts_changes: bool,
        send: impl FnOnce(&Worker, &DisplayKey),
    ) -> (Vec<f32>, Reading) {
        let log = Log::default();
        let (sender, mut readings) = unbounded();
        let (commands, receiver) = channel();
        let display = fixtures::displays().remove(0);
        let key = display.key.clone();
        let worker = Worker::from(commands);
        worker.connect(vec![display]);
        send(&worker, &key);
        drop(worker);
        let changes = log.clone();
        run(
            &move |_: &Display| FakeDimmer {
                method,
                accepts_changes,
                log: changes.clone(),
                ..FakeDimmer::default()
            },
            &receiver,
            &sender,
            SEARCH_INTERVAL,
        );
        let changes = log.lock().unwrap().clone();
        (changes, readings.try_recv().unwrap().remove(0))
    }

    #[test]
    fn a_fast_slider_sends_only_the_last_value() {
        let (changes, reading) = run_commands(BrightnessMethod::Command, true, |worker, key| {
            for level in [0.1, 0.2, 0.3] {
                worker.change(key.clone(), level);
            }
        });
        assert_eq!(changes, [0.3]);
        assert_eq!(reading.level, Some(0.3));
        assert_eq!(reading.changes, 3);
        assert!(reading.accepts_changes);
    }

    #[test]
    fn only_a_darkened_image_needs_its_value_again() {
        let restore = |worker: &Worker, _: &DisplayKey| worker.restore();
        let (changes, _) = run_commands(BrightnessMethod::Image, true, restore);
        assert_eq!(changes, [0.8]);
        for method in [BrightnessMethod::System, BrightnessMethod::Command] {
            let (changes, _) = run_commands(method, true, restore);
            assert_eq!(changes, [0.; 0], "{method:?}");
        }
    }

    /// Returns when the thread read the color profiles of all displays again, as the
    /// number of earlier changes, and the changes.
    fn restore_displays(method: BrightnessMethod) -> (Vec<usize>, Vec<f32>) {
        let (log, resets) = (Log::default(), Arc::<Mutex<Vec<usize>>>::default());
        let (sender, _readings) = unbounded();
        let (commands, receiver) = channel();
        let worker = Worker::from(commands);
        worker.connect(fixtures::displays());
        worker.restore();
        drop(worker);
        let connect = |_: &Display| FakeDimmer {
            method,
            log: log.clone(),
            resets: resets.clone(),
            ..FakeDimmer::default()
        };
        run(&connect, &receiver, &sender, SEARCH_INTERVAL);
        (resets.lock().unwrap().clone(), log.lock().unwrap().clone())
    }

    #[test]
    fn all_images_get_their_color_profiles_before_the_first_change() {
        use BrightnessMethod::{Command, Image};
        assert_eq!(restore_displays(Image), (vec![0], vec![0.8; 3]));
        assert_eq!(restore_displays(Command), (vec![], vec![]));
    }

    #[test]
    fn a_new_value_replaces_the_value_to_restore() {
        let (changes, _) = run_commands(BrightnessMethod::Image, true, |worker, key| {
            worker.restore();
            worker.change(key.clone(), 0.4);
        });
        assert_eq!(changes, [0.4]);
    }

    /// Waits for the next answer of the thread.
    fn next_reading(readings: &mut UnboundedReceiver<Vec<Reading>>) -> Vec<Reading> {
        const ATTEMPTS: usize = 1_000;
        for _ in 0..ATTEMPTS {
            if let Ok(reading) = readings.try_recv() {
                return reading;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("the thread does not answer");
    }

    #[test]
    fn a_display_with_a_new_identifier_has_a_new_control() {
        let log = Log::default();
        let changes = log.clone();
        let identifiers = Arc::new(Mutex::new(Vec::new()));
        let connected = identifiers.clone();
        let (sender, mut readings) = unbounded();
        let worker = Worker::start(
            move |display: &Display| {
                connected.lock().unwrap().push(display.id);
                FakeDimmer {
                    log: changes.clone(),
                    ..FakeDimmer::default()
                }
            },
            sender,
        );
        let mut displays = fixtures::displays();
        displays.truncate(2);
        for new_id in [2, 2, 9] {
            displays[0].id = new_id;
            worker.connect(displays.clone());
            next_reading(&mut readings);
        }
        // The other display keeps its control.
        assert_eq!(*identifiers.lock().unwrap(), [2, 3, 9]);
        // The new control darkens the image again.
        worker.restore();
        worker.read();
        next_reading(&mut readings);
        assert_eq!(*log.lock().unwrap(), [0.8, 0.8]);
    }

    /// Connects a display, and then reads its brightness twice. Each search for the
    /// method finds the next one of `results`: the method, and whether the display
    /// answers. Returns the last reading, the number of searches, and the number of
    /// restored images.
    fn search<const COUNT: usize>(
        display: Display,
        results: [(BrightnessMethod, bool); COUNT],
        interval: Duration,
    ) -> (Reading, usize, usize) {
        let searches = Arc::new(AtomicUsize::new(0));
        let restorations = Arc::<AtomicUsize>::default();
        let (counter, restored) = (searches.clone(), restorations.clone());
        let connect = move |_: &Display| {
            let (method, answers) = results[counter.fetch_add(1, Ordering::Relaxed)];
            FakeDimmer {
                method,
                answers,
                restorations: restored.clone(),
                ..FakeDimmer::default()
            }
        };
        let (sender, mut readings) = unbounded();
        let (commands, receiver) = channel();
        let worker = Worker::from(commands);
        let thread = thread::spawn(move || run(&connect, &receiver, &sender, interval));
        worker.connect(vec![display]);
        next_reading(&mut readings);
        worker.read();
        next_reading(&mut readings);
        worker.read();
        let reading = next_reading(&mut readings).remove(0);
        drop(worker);
        thread.join().unwrap();
        let count = |counter: Arc<AtomicUsize>| counter.load(Ordering::Relaxed);
        (reading, count(searches), count(restorations))
    }

    #[test]
    fn a_slow_display_accepts_commands_later() {
        use BrightnessMethod::{Command, Image};
        let results = [(Image, true), (Image, true), (Command, true)];
        let (reading, searches, restorations) =
            search(fixtures::displays().remove(0), results, Duration::ZERO);
        assert_eq!(reading.method, Command);
        assert_eq!(searches, 3);
        // The image must not stay dark, because the backlight is dark already.
        assert_eq!(restorations, 1);
    }

    #[test]
    fn a_lost_connection_returns() {
        use BrightnessMethod::Command;
        let results = [(Command, false), (Command, true)];
        let (reading, searches, _) =
            search(fixtures::displays().remove(0), results, Duration::ZERO);
        assert_eq!(reading.level, Some(0.8));
        assert_eq!(searches, 2, "the display answers after the second search");
    }

    #[test]
    fn the_reading_that_finds_a_lost_connection_restores_it() {
        let searches = AtomicUsize::new(0);
        let (sender, mut readings) = unbounded();
        let (commands, receiver) = channel();
        let worker = Worker::from(commands);
        worker.connect(vec![fixtures::displays().remove(0)]);
        worker.read();
        drop(worker);
        let connect = |_: &Display| FakeDimmer {
            method: BrightnessMethod::Command,
            answers: searches.fetch_add(1, Ordering::Relaxed) > 0,
            ..FakeDimmer::default()
        };
        run(&connect, &receiver, &sender, Duration::ZERO);
        assert_eq!(readings.try_recv().unwrap()[0].level, Some(0.8));
    }

    #[test]
    fn a_search_needs_a_reason_and_a_pause() {
        use BrightnessMethod::{Command, Image, System};
        let external = || fixtures::displays().remove(0);
        for (display, result, interval) in [
            (external(), (Image, true), SEARCH_INTERVAL),
            (external(), (Command, false), SEARCH_INTERVAL),
            (external(), (Command, true), Duration::ZERO),
            (external(), (System, false), Duration::ZERO),
            (fixtures::built_in(), (Image, true), Duration::ZERO),
        ] {
            let (_, searches, _) = search(display, [result], interval);
            assert_eq!(searches, 1, "{result:?} with the interval {interval:?}");
        }
    }

    #[test]
    fn a_rejected_change_reports_the_real_value() {
        let (_, reading) = run_commands(BrightnessMethod::Command, false, |worker, key| {
            worker.change(key.clone(), 0.1);
        });
        assert_eq!(reading.level, Some(0.8));
        assert!(!reading.accepts_changes);
    }
}
