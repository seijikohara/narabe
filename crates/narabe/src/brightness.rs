//! The thread that talks to the displays about their brightness.
//!
//! An external display needs up to a few hundred milliseconds for each answer.
//! The user interface must not wait for it. While the user moves a slider, the
//! thread sends only the newest value.

use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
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
/// The time between the last change of a display and the check of its value. Some
/// displays change their brightness gradually.
const CHECK_DELAY: Duration = Duration::from_secs(1);
/// The largest difference between a requested and an actual value that is only a
/// rounding. A display with ten steps rounds by up to 0.05.
const ROUNDING: f32 = 0.055;

/// The brightness of a display.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub key: DisplayKey,
    pub method: BrightnessMethod,
    /// The brightness from 0 to 1. `None` means that the display does not answer.
    pub level: Option<f32>,
    pub last_change: LastChange,
    /// The number of changes for all displays that the thread received before the
    /// reading. A reading with a smaller number than the last request is too old.
    pub changes: u64,
}

/// The answer of a display to the last change of its brightness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LastChange {
    /// The display accepted the change, or there was none.
    Accepted,
    /// The display answered with an error.
    Rejected,
    /// The display received the command, but it still has another brightness.
    Ignored,
}

/// A command for the thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Uses these displays from now on, and reads their brightness.
    Connect(Vec<Display>),
    /// Reads the brightness again. The user can change it with the keyboard. The
    /// thread also searches for the method again if a display did not answer.
    Read,
    /// Reads the brightness again before a shortcut changes it. The thread searches
    /// only for the method of a display that lost its connection, because each other
    /// search would delay the shortcut.
    Measure,
    /// Reads the color profiles again, and darkens the images again. macOS removes
    /// the change of an image when the Mac wakes up, when a display connects, and
    /// when a display gets another color profile.
    Restore,
    /// Does the same as [`Self::Restore`], but only if macOS replaced the table of a
    /// dark image. [`Self::Restore`] itself can cause a report about the profiles,
    /// and the images would flash again after each one. If macOS does not accept the
    /// dimming, the next attempt needs another table of macOS or [`Self::Restore`].
    Check,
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
            .spawn(move || run(&connect, &receiver, &readings, Times::default()));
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

    pub fn measure(&self) {
        self.send(Command::Measure);
    }

    pub fn restore(&self) {
        self.send(Command::Restore);
    }

    pub fn check(&self) {
        self.send(Command::Check);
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

/// The times of the thread. The tests use shorter ones.
#[derive(Clone, Copy, Debug)]
struct Times {
    /// See [`SEARCH_INTERVAL`].
    search: Duration,
    /// See [`CHECK_DELAY`].
    check: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            search: SEARCH_INTERVAL,
            check: CHECK_DELAY,
        }
    }
}

/// The changes that a display possibly ignored.
#[derive(Default)]
struct Unchecked {
    levels: BTreeMap<DisplayKey, f32>,
    /// The time of the check. `None` means that no change waits for it.
    due: Option<Instant>,
}

impl Unchecked {
    /// Waits for the next command. Returns `Ok(None)` if the time of the check
    /// comes first, and an error if no command can follow.
    fn wait(&self, commands: &Receiver<Command>) -> Result<Option<Command>, RecvTimeoutError> {
        let Some(due) = self.due else {
            let command = commands.recv();
            return command
                .map(Some)
                .map_err(|_| RecvTimeoutError::Disconnected);
        };
        match commands.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Err(RecvTimeoutError::Timeout) => Ok(None),
            result => result.map(Some),
        }
    }

    /// Reads each changed value once. Returns the values of the displays that
    /// ignored the change. A display that does not answer is not one of them.
    fn check<D: Dimmer>(
        &mut self,
        controls: &mut BTreeMap<DisplayKey, Control<D>>,
    ) -> BTreeMap<DisplayKey, f32> {
        self.due = None;
        let levels = mem::take(&mut self.levels).into_iter();
        levels
            .filter_map(|(key, requested)| {
                let actual = controls.get_mut(&key)?.level()?;
                (!is_same_level(requested, actual)).then_some((key, actual))
            })
            .collect()
    }
}

fn is_same_level(requested: f32, actual: f32) -> bool {
    (requested - actual).abs() <= ROUNDING
}

fn run<D: Dimmer>(
    connect: &impl Fn(&Display) -> D,
    commands: &Receiver<Command>,
    readings: &UnboundedSender<Vec<Reading>>,
    times: Times,
) {
    let mut controls: BTreeMap<DisplayKey, Control<D>> = BTreeMap::new();
    let mut received_changes = 0;
    let mut unchecked = Unchecked::default();
    while let Ok(command) = unchecked.wait(commands) {
        let mut ignored = if command.is_none() {
            unchecked.check(&mut controls)
        } else {
            BTreeMap::new()
        };
        let mut has_to_read = false;
        let mut displays = None;
        let mut has_to_search = false;
        let mut can_reconnect = false;
        let mut has_to_restore = false;
        let mut has_to_check = false;
        let mut changes = BTreeMap::new();
        for command in command.into_iter().chain(commands.try_iter()) {
            match command {
                Command::Connect(connected) => displays = Some(connected),
                Command::Read => {
                    has_to_read = true;
                    has_to_search = true;
                    can_reconnect = true;
                }
                Command::Measure => {
                    has_to_read = true;
                    can_reconnect = true;
                }
                Command::Restore => has_to_restore = true,
                Command::Check => has_to_check = true,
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
            // A new control can restore an image, which also darkens the others again.
            D::disconnect_images(&displays);
            for display in displays {
                controls
                    .entry(display.key.clone())
                    .or_insert_with(|| Control::new(display, connect));
            }
            has_to_read = true;
        }
        if has_to_search {
            for control in controls.values_mut() {
                control.search_again(connect, times.search);
            }
        }
        // After a connection or a sleep, macOS can accept the images later. The next
        // check must then find them.
        let has_to_settle = has_to_check
            && !has_to_restore
            && image_of(&controls).is_some_and(|image| image.dimmer.needs_reset());
        if has_to_restore || has_to_settle {
            if let Some(image) = image_of(&controls) {
                image.dimmer.reset_images();
            }
            for (key, control) in &mut controls {
                if !changes.contains_key(key) {
                    restore(key, &mut control.dimmer);
                }
            }
        }
        let mut rejected = BTreeSet::new();
        for (key, level) in changes {
            // The change arrived during the check, so the result is too old.
            ignored.remove(&key);
            let Some(control) = controls.get_mut(&key) else {
                continue;
            };
            if let Err(error) = control.set_level(level) {
                log::warn!("Cannot change the brightness of {}: {error}", key.0);
                unchecked.levels.remove(&key);
                rejected.insert(key);
                has_to_read = true;
            } else if control.dimmer.method() == BrightnessMethod::Command {
                // The commands over the cable have no confirmation.
                unchecked.levels.insert(key, level);
                unchecked.due = Some(Instant::now() + times.check);
            }
        }
        if has_to_settle && let Some(image) = image_of(&controls) {
            image.dimmer.settle_images();
        }
        // The slider must return to the real value.
        has_to_read |= !ignored.is_empty();
        if has_to_read {
            let values = controls.iter_mut().map(|(key, control)| {
                let ignored = ignored.get(key).copied();
                let mut level = ignored.or_else(|| control.level());
                // The connection can end without a report of macOS.
                if level.is_none() && can_reconnect && control.search_again(connect, times.search) {
                    level = control.level();
                }
                Reading {
                    key: key.clone(),
                    method: control.dimmer.method(),
                    level,
                    last_change: if ignored.is_some() {
                        LastChange::Ignored
                    } else if rejected.contains(key) {
                        LastChange::Rejected
                    } else {
                        LastChange::Accepted
                    },
                    changes: received_changes,
                }
            });
            if readings.unbounded_send(values.collect()).is_err() {
                return;
            }
        }
    }
}

/// Returns one of the displays whose images the app darkens. One call of it checks,
/// restores, or accepts the images of all displays.
fn image_of<D: Dimmer>(controls: &BTreeMap<DisplayKey, Control<D>>) -> Option<&Control<D>> {
    let mut controls = controls.values();
    controls.find(|control| control.dimmer.method() == BrightnessMethod::Image)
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
    use std::{
        cell::RefCell,
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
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
        /// The only value that the display rejects.
        rejected_level: Option<f32>,
        log: Log,
        /// Whether the display accepts a change without an effect.
        ignores_changes: bool,
        /// The number of readings.
        readings: Arc<AtomicUsize>,
        /// The number of images that the thread restored.
        restorations: Arc<AtomicUsize>,
        /// The number of values in the log when the thread read the color profiles.
        resets: Arc<Mutex<Vec<usize>>>,
        /// The number of values in the log when the thread accepted the images.
        settlements: Arc<Mutex<Vec<usize>>>,
        /// Whether a dark image has another table than the one of the app.
        needs_reset: bool,
        /// Sends a change of the user during the second reading, which is the
        /// check of the first change.
        user: Arc<Mutex<Option<(Worker, DisplayBrightness)>>>,
    }

    impl Default for FakeDimmer {
        fn default() -> Self {
            Self {
                method: BrightnessMethod::Image,
                level: 0.8,
                answers: true,
                accepts_changes: true,
                rejected_level: None,
                log: Log::default(),
                ignores_changes: false,
                readings: Arc::default(),
                restorations: Arc::default(),
                resets: Arc::default(),
                settlements: Arc::default(),
                needs_reset: false,
                user: Arc::default(),
            }
        }
    }

    thread_local! {
        /// The identifiers that the thread reported before the last connection.
        static CONNECTED: RefCell<Vec<u32>> = RefCell::default();
    }

    impl Dimmer for FakeDimmer {
        fn method(&self) -> BrightnessMethod {
            self.method
        }

        fn level(&mut self) -> Result<f32, Error> {
            let earlier_readings = self.readings.fetch_add(1, Ordering::Relaxed);
            if earlier_readings == 1
                && let Some((worker, change)) = self.user.lock().unwrap().take()
            {
                worker.change(change.key, change.level);
            }
            self.answers.then_some(self.level).ok_or(Error::Brightness)
        }

        fn set_level(&mut self, level: f32) -> Result<(), Error> {
            if !self.accepts_changes || self.rejected_level == Some(level) {
                return Err(Error::Brightness);
            }
            if !self.ignores_changes {
                self.level = level;
            }
            self.log.lock().unwrap().push(level);
            Ok(())
        }

        fn restore_image(&self) {
            self.restorations.fetch_add(1, Ordering::Relaxed);
        }

        fn disconnect_images(connected: &[Display]) {
            let identifiers = connected.iter().map(|display| display.id);
            CONNECTED.set(identifiers.collect());
        }

        fn needs_reset(&self) -> bool {
            self.needs_reset
        }

        fn reset_images(&self) {
            let count = self.log.lock().unwrap().len();
            self.resets.lock().unwrap().push(count);
        }

        fn settle_images(&self) {
            let count = self.log.lock().unwrap().len();
            self.settlements.lock().unwrap().push(count);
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
            Times::default(),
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
        assert_eq!(reading.last_change, LastChange::Accepted);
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
    fn restore_displays(
        method: BrightnessMethod,
        needs_reset: bool,
        send: fn(&Worker),
    ) -> (Vec<usize>, Vec<f32>) {
        let (log, resets) = (Log::default(), Arc::<Mutex<Vec<usize>>>::default());
        let (sender, _readings) = unbounded();
        let (commands, receiver) = channel();
        let worker = Worker::from(commands);
        worker.connect(fixtures::displays());
        send(&worker);
        drop(worker);
        let connect = |_: &Display| FakeDimmer {
            method,
            log: log.clone(),
            resets: resets.clone(),
            needs_reset,
            ..FakeDimmer::default()
        };
        run(&connect, &receiver, &sender, Times::default());
        (resets.lock().unwrap().clone(), log.lock().unwrap().clone())
    }

    #[test]
    fn all_images_get_their_color_profiles_before_the_first_change() {
        use BrightnessMethod::{Command, Image};
        let all = (vec![0], vec![0.8; 3]);
        let nothing = (vec![], vec![]);
        for needs_reset in [false, true] {
            let restore = |method| restore_displays(method, needs_reset, Worker::restore);
            assert_eq!(restore(Image), all);
            assert_eq!(restore(Command), nothing);
        }
        // The report about a profile can be the result of the last reset.
        let check = |method, needs_reset| restore_displays(method, needs_reset, Worker::check);
        assert_eq!(check(Image, true), all);
        assert_eq!(check(Image, false), nothing);
        assert_eq!(check(Command, true), nothing);
    }

    #[test]
    fn only_a_check_accepts_the_images_after_all_changes() {
        let settle = |send: fn(&Worker)| {
            let settlements = Arc::<Mutex<Vec<usize>>>::default();
            let (sender, _readings) = unbounded();
            let (commands, receiver) = channel();
            let log = Log::default();
            let worker = Worker::from(commands);
            worker.connect(fixtures::displays());
            send(&worker);
            drop(worker);
            let connect = |_: &Display| FakeDimmer {
                log: log.clone(),
                settlements: settlements.clone(),
                needs_reset: true,
                ..FakeDimmer::default()
            };
            run(&connect, &receiver, &sender, Times::default());
            settlements.lock().unwrap().clone()
        };
        assert_eq!(settle(Worker::check), [3]);
        // The Mac can accept the levels later after it wakes up.
        assert_eq!(settle(Worker::restore), [0; 0]);
        let both = |worker: &Worker| {
            worker.check();
            worker.restore();
        };
        assert_eq!(settle(both), [0; 0]);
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

    #[test]
    fn the_images_lose_old_identifiers_before_a_new_control() {
        let mut displays = fixtures::displays();
        let (sender, _readings) = unbounded();
        let (commands, receiver) = channel();
        let worker = Worker::from(commands);
        worker.connect(displays.clone());
        displays.remove(0);
        displays[0].id = 9;
        let expected: Vec<_> = displays.iter().map(|display| display.id).collect();
        worker.connect(displays);
        drop(worker);
        let connect = |_: &Display| {
            assert_eq!(CONNECTED.with_borrow(Clone::clone), expected);
            FakeDimmer::default()
        };
        run(&connect, &receiver, &sender, Times::default());
        assert_eq!(CONNECTED.take(), expected);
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
        let times = Times {
            search: interval,
            ..Times::default()
        };
        let thread = thread::spawn(move || run(&connect, &receiver, &sender, times));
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
        for read in [Worker::read, Worker::measure] {
            find_lost_connection(read);
        }
    }

    fn find_lost_connection(read: fn(&Worker)) {
        let searches = AtomicUsize::new(0);
        let (sender, mut readings) = unbounded();
        let (commands, receiver) = channel();
        let worker = Worker::from(commands);
        worker.connect(vec![fixtures::displays().remove(0)]);
        read(&worker);
        drop(worker);
        let connect = |_: &Display| FakeDimmer {
            method: BrightnessMethod::Command,
            answers: searches.fetch_add(1, Ordering::Relaxed) > 0,
            ..FakeDimmer::default()
        };
        let times = Times {
            search: Duration::ZERO,
            ..Times::default()
        };
        run(&connect, &receiver, &sender, times);
        assert_eq!(readings.try_recv().unwrap()[0].level, Some(0.8));
    }

    #[test]
    fn a_shortcut_does_not_wait_for_a_search() {
        let searches = AtomicUsize::new(0);
        let (sender, mut readings) = unbounded();
        let (commands, receiver) = channel();
        let worker = Worker::from(commands);
        worker.connect(vec![fixtures::displays().remove(0)]);
        worker.measure();
        drop(worker);
        let connect = |_: &Display| {
            searches.fetch_add(1, Ordering::Relaxed);
            FakeDimmer::default()
        };
        let times = Times {
            search: Duration::ZERO,
            ..Times::default()
        };
        run(&connect, &receiver, &sender, times);
        assert_eq!(readings.try_recv().unwrap()[0].level, Some(0.8));
        assert_eq!(searches.load(Ordering::Relaxed), 1);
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

    /// Connects a display, and changes its brightness three times. Returns the answer
    /// after the slider stopped, and the number of readings after the first one.
    fn check(dimmer: impl Fn() -> FakeDimmer + Send + 'static) -> (Option<Reading>, usize) {
        const CHECK_DELAY: Duration = Duration::from_millis(60);
        let count = Arc::<AtomicUsize>::default();
        let counter = count.clone();
        let (sender, mut readings) = unbounded();
        let (commands, receiver) = channel();
        let worker = Worker::from(commands);
        let connect = move |_: &Display| FakeDimmer {
            readings: counter.clone(),
            ..dimmer()
        };
        let times = Times {
            check: CHECK_DELAY,
            ..Times::default()
        };
        let thread = thread::spawn(move || run(&connect, &receiver, &sender, times));
        worker.connect(vec![fixtures::displays().remove(0)]);
        next_reading(&mut readings);
        let before = count.load(Ordering::Relaxed);
        for level in [0.7, 0.4, 0.2] {
            worker.change(fixtures::key(fixtures::LEFT), level);
        }
        // The thread must not read the value more than once.
        thread::sleep(CHECK_DELAY * 5);
        drop(worker);
        thread.join().unwrap();
        let reading = readings
            .try_recv()
            .ok()
            .map(|mut readings| readings.remove(0));
        assert!(readings.try_recv().is_err(), "the thread answers once");
        (reading, count.load(Ordering::Relaxed) - before)
    }

    #[test]
    fn a_change_without_an_effect_is_visible() {
        let dimmer = |method, ignores_changes, answers| {
            move || FakeDimmer {
                method,
                ignores_changes,
                answers,
                ..FakeDimmer::default()
            }
        };
        let (reading, count) = check(dimmer(BrightnessMethod::Command, true, true));
        let reading = reading.unwrap();
        assert_eq!(reading.last_change, LastChange::Ignored);
        assert_eq!((reading.level, reading.changes), (Some(0.8), 3));
        assert_eq!(count, 1);
        // The slider already shows the correct value.
        assert_eq!(
            check(dimmer(BrightnessMethod::Command, false, true)),
            (None, 1)
        );
        // Nobody knows the value of a display that does not answer.
        assert_eq!(
            check(dimmer(BrightnessMethod::Command, true, false)),
            (None, 1)
        );
        // macOS adapts its value itself, and the app knows the light of an image.
        for method in [BrightnessMethod::System, BrightnessMethod::Image] {
            assert_eq!(check(dimmer(method, true, true)), (None, 0), "{method:?}");
        }
    }

    /// Changes the brightness of a display that ignores each change. The user changes
    /// the brightness again during the check. Returns the answers of the thread.
    fn change_during_check(level: f32, accepts_changes: bool) -> Vec<Reading> {
        let key = fixtures::key(fixtures::LEFT);
        let (sender, mut readings) = unbounded();
        let (commands, receiver) = channel();
        let worker = Worker::from(commands.clone());
        worker.connect(vec![fixtures::displays().remove(0)]);
        worker.change(key.clone(), 0.2);
        drop(worker);
        let change = DisplayBrightness { key, level };
        let user = Arc::new(Mutex::new(Some((Worker::from(commands), change))));
        let connect = |_: &Display| FakeDimmer {
            method: BrightnessMethod::Command,
            ignores_changes: true,
            rejected_level: (!accepts_changes).then_some(level),
            user: user.clone(),
            ..FakeDimmer::default()
        };
        let times = Times {
            check: Duration::from_millis(5),
            ..Times::default()
        };
        run(&connect, &receiver, &sender, times);
        let answers = std::iter::from_fn(|| readings.try_recv().ok());
        answers.map(|mut readings| readings.remove(0)).collect()
    }

    #[test]
    fn a_change_during_the_check_replaces_its_result() {
        // The display has the brightness of the second change.
        let answers = change_during_check(0.8, true);
        assert_eq!(answers.len(), 1, "{answers:?}");
        assert_eq!(answers[0].changes, 1);

        let answers = change_during_check(0.4, false);
        assert_eq!(answers.len(), 2, "{answers:?}");
        assert_eq!(answers[1].last_change, LastChange::Rejected);
        assert_eq!((answers[1].level, answers[1].changes), (Some(0.8), 2));
    }

    #[test]
    fn a_rounded_value_is_no_difference() {
        for (requested, actual, is_same) in [
            (0.5, 0.5, true),
            // The display has 10 steps.
            (0.55, 0.6, true),
            (0.5, 0.4375, false),
            (0., 1., false),
        ] {
            assert_eq!(
                is_same_level(requested, actual),
                is_same,
                "{requested} {actual}"
            );
        }
    }

    #[test]
    fn a_rejected_change_reports_the_real_value() {
        let (_, reading) = run_commands(BrightnessMethod::Command, false, |worker, key| {
            worker.change(key.clone(), 0.1);
        });
        assert_eq!(reading.level, Some(0.8));
        assert_eq!(reading.last_change, LastChange::Rejected);
    }
}
