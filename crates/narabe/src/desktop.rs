//! The state of the app: the displays, their brightness, and the last change.

use std::{
    any::Any,
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    mem,
    time::{Duration, Instant},
};

use futures_channel::mpsc;
use gpui_kit::{App, Context, Entity, EventEmitter, Global, Subscription, Task};
use narabe_core::{
    Action, Desk, DesktopSize, Diagonal, Display, DisplayBrightness, DisplayKey, DisplayName,
    Layout, LengthUnit, ModeKey, Phase, Reconnections, Request, Trial, complete_names, desk_for,
    labels, match_text_sizes,
};
use narabe_macos::{BrightnessMethod, Error, KeyPress, Lifetime, Shortcut, pointer_display};

use crate::{
    brightness::{LastChange, Reading, Worker},
    settings::{self, Command, DimmedLevel, Settings},
    system::System,
};

/// The time between two steps of a trial, and between two attempts to read the
/// displays.
const SECOND: Duration = Duration::from_secs(1);
/// The message after macOS rejected each attempt to end a trial.
const NO_WAY_BACK: &str = "macOS did not restore the earlier arrangement. Click Revert to try \
                           again, or quit Narabe";
/// The message after displays disconnected repeatedly.
const REPEATED_CONNECTION: &str = "Narabe no longer arranges these displays, because they \
                                   disconnected several times";
/// The change of the brightness with one press of a shortcut. The keyboard of a
/// Mac uses the same 16 steps.
pub const BRIGHTNESS_STEP: f32 = 1. / 16.;
/// The smallest difference of the brightness that the user can see.
const VISIBLE_DIFFERENCE: f32 = 0.02;

/// The time after which the app reads the brightness of a display again before a
/// step. The user can change it with the keyboard or with the buttons on the display.
const FRESH_TIME: Duration = Duration::from_secs(2);
/// The time between the last change of the brightness and the change of the
/// settings. The app saves each position of a moving slider only for a display that
/// already has a saved dimming.
const SAVE_DELAY: Duration = Duration::from_secs(1);

/// The global access to the state.
struct Shared(Entity<Desktop>);

impl Global for Shared {}

/// Something that the user must know.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// The app shows a new arrangement. The user must confirm it.
    TrialStarted,
    /// The displays or the phase of the trial changed. The user can still answer.
    TrialContinued,
    /// The user or the time ended the trial.
    TrialEnded,
    /// macOS restored the arrangement before the trial, after it rejected the
    /// attempts of the app.
    Recovered,
    /// The app applied a desk after a connection of its displays or after its start.
    Restored(String),
    Failed(String),
}

impl EventEmitter<Notice> for Desktop {}

/// The last requested brightness of a display.
struct BrightnessRequest {
    level: f32,
    /// The number of requests for all displays until this one.
    number: u64,
}

/// The connected displays.
pub struct Desktop {
    system: Box<dyn System>,
    worker: Worker,
    displays: Vec<Display>,
    /// The identifiers of the displays that the thread uses.
    connected: BTreeMap<DisplayKey, u32>,
    labels: Vec<String>,
    brightness: BTreeMap<DisplayKey, Reading>,
    /// The requests that no reading contains yet.
    brightness_requests: BTreeMap<DisplayKey, BrightnessRequest>,
    /// The number of requests since the start of the app.
    brightness_request_count: u64,
    /// The time of the last reading or request for each display.
    known_at: BTreeMap<DisplayKey, Instant>,
    /// The steps that wait for a reading.
    waiting_steps: BTreeMap<DisplayKey, Vec<f32>>,
    /// The displays that need their saved dimming no more, because the app already
    /// restored it or because the user changed the brightness.
    dimmed_before: BTreeSet<DisplayKey>,
    /// Saves the dimming after the last change.
    saving: Option<Task<()>>,
    trial: Option<Trial>,
    /// The brightness of a desk that the user has not confirmed yet.
    trial_brightness: Vec<DisplayBrightness>,
    /// Continues the trial in each second.
    countdown: Option<Task<()>>,
    reconnections: Reconnections,
    /// Whether other displays connected and the app has not arranged them yet.
    has_new_displays: bool,
    /// Whether macOS has not reported the displays since the start of the app. An
    /// empty list is a report.
    waits_for_first_reading: bool,
    _quit: Subscription,
}

impl Desktop {
    /// Reads the displays. `readings` are the answers of `worker`.
    pub fn new(
        system: Box<dyn System>,
        worker: Worker,
        mut readings: mpsc::UnboundedReceiver<Vec<Reading>>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.spawn(async move |this, cx| {
            while let Ok(readings) = readings.recv().await {
                let result = this.update(cx, |this, cx| this.on_readings(readings, cx));
                if result.is_err() {
                    return;
                }
            }
        })
        .detach();
        let first_reading = named_displays(&*system, cx);
        let waits_for_first_reading = first_reading.is_err();
        let displays = first_reading.unwrap_or_else(|error| {
            log::warn!("{error}");
            refresh_later(cx);
            Vec::new()
        });
        worker.connect(displays.clone());
        Self {
            system,
            worker,
            connected: identifiers(&displays),
            labels: labels(&displays),
            displays,
            brightness: BTreeMap::new(),
            brightness_requests: BTreeMap::new(),
            brightness_request_count: 0,
            known_at: BTreeMap::new(),
            waiting_steps: BTreeMap::new(),
            dimmed_before: BTreeSet::new(),
            saving: None,
            trial: None,
            trial_brightness: Vec::new(),
            countdown: None,
            reconnections: Reconnections::default(),
            has_new_displays: false,
            waits_for_first_reading,
            _quit: cx.on_app_quit(|this, cx| {
                this.save_dimming(cx);
                async {}
            }),
        }
    }

    /// Makes the state available to all windows.
    pub fn share(entity: Entity<Self>, cx: &mut App) {
        cx.set_global(Shared(entity));
    }

    /// Returns the shared state.
    pub fn shared(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    pub fn displays(&self) -> &[Display] {
        &self.displays
    }

    pub fn display(&self, key: &DisplayKey) -> Option<&Display> {
        self.displays.iter().find(|display| &display.key == key)
    }

    /// Returns the displays with the names that the app shows.
    pub fn labeled_displays(&self) -> impl Iterator<Item = (&Display, &str)> {
        self.displays
            .iter()
            .zip(self.labels.iter().map(String::as_str))
    }

    pub fn label(&self, key: &DisplayKey) -> Option<&str> {
        self.labeled_displays()
            .find(|(display, _)| &display.key == key)
            .map(|(_, label)| label)
    }

    /// Returns the display with an identifier of Core Graphics.
    pub fn display_with_id(&self, id: u64) -> Option<&Display> {
        self.displays
            .iter()
            .find(|display| u64::from(display.id) == id)
    }

    /// Returns the number of a display in the app. The numbers start with 1 and
    /// increase from left to right.
    pub fn number(&self, key: &DisplayKey) -> Option<usize> {
        let layout = self.layout();
        let mut order: Vec<_> = self.displays.iter().map(|display| &display.key).collect();
        order.sort_by_key(|key| layout.area(key).map(|area| (area.origin.x, area.origin.y)));
        let position = order.iter().position(|other| *other == key)?;
        Some(position + 1)
    }

    /// Returns two displays of the same model. macOS can confuse them.
    ///
    /// Returns `None` if there are more or fewer displays of one model, because
    /// the pair is not clear.
    pub fn twins(&self) -> Option<(&DisplayKey, &DisplayKey)> {
        let shown = || {
            let displays = self.displays.iter();
            displays.filter(|display| display.placement.mirrors.is_none())
        };
        shown().find_map(|display| {
            let same: Vec<_> = shown()
                .filter(|other| other.name == display.name)
                .map(|other| &other.key)
                .collect();
            match same[..] {
                [first, second] => Some((first, second)),
                _ => None,
            }
        })
    }

    /// Returns whether [`Self::match_text_sizes`] has no effect.
    pub fn has_matching_texts(&self, reference: &DisplayKey) -> bool {
        match_text_sizes(&self.displays, reference).is_empty()
    }

    /// Returns whether the displays have the arrangement of a desk.
    ///
    /// The function ignores the brightness that macOS controls. macOS adapts it to
    /// the light of the room all the time.
    pub fn is_current(&self, desk: &Desk) -> bool {
        let has_brightness = |saved: &DisplayBrightness| {
            self.brightness(&saved.key).is_none_or(|reading| {
                let level = reading.level.unwrap_or(saved.level);
                reading.method == BrightnessMethod::System
                    || (level - saved.level).abs() < VISIBLE_DIFFERENCE
            })
        };
        desk.layout_for(&self.displays) == Some(self.layout())
            && desk.brightness.iter().all(has_brightness)
    }

    pub fn layout(&self) -> Layout {
        Layout::of(&self.displays)
    }

    pub fn brightness(&self, key: &DisplayKey) -> Option<&Reading> {
        self.brightness.get(key)
    }

    /// Returns the arrangement that the user has not confirmed yet.
    pub fn trial(&self) -> Option<&Trial> {
        self.trial.as_ref()
    }

    /// Returns the display with the pointer, or the main display.
    pub fn display_with_pointer(&self) -> Option<&Display> {
        let pointer = pointer_display();
        self.displays
            .iter()
            .find(|display| Some(display.id) == pointer)
            .or_else(|| self.main_display())
    }

    pub fn main_display(&self) -> Option<&Display> {
        self.displays.iter().find(|display| display.is_main())
    }

    /// Reads the brightness again, for example when the panel opens.
    pub fn read_brightness(&self) {
        self.worker.read();
    }

    /// Darkens the images again after macOS reported a change of the displays. If macOS
    /// rejected the saved dimming of an image, its next reading starts another attempt.
    pub fn restore_images(&self) {
        self.worker.restore();
        if self.brightness.values().any(lacks_dimming) {
            self.worker.read();
        }
    }

    /// Darkens the images again if a display has another color profile. The function
    /// starts no other attempt for a rejected dimming. Each attempt can cause the next
    /// report about the profiles.
    pub fn check_images(&self) {
        self.worker.check();
    }

    /// Darkens the images again after the Mac wakes up, and checks the connections
    /// to the displays. macOS does not report a change of the displays after each
    /// sleep.
    pub fn wake_up(&self) {
        self.worker.restore();
        self.worker.read();
    }

    /// Changes the size of the desktop on a display.
    pub fn set_size(&mut self, key: &DisplayKey, size: DesktopSize, cx: &mut Context<Self>) {
        let mode = self
            .display(key)
            .and_then(|display| display.mode_with_size(size));
        if let Some(mode) = mode {
            self.set_mode(key, mode, cx);
        }
    }

    pub fn set_mode(&mut self, key: &DisplayKey, mode: ModeKey, cx: &mut Context<Self>) {
        let mut layout = self.layout();
        layout.set_mode(key, mode);
        self.change(layout, cx);
    }

    /// Returns the unit for the diagonal of a display.
    pub fn length_unit(&self) -> LengthUnit {
        self.system.length_unit()
    }

    /// Returns the active shortcuts of macOS.
    pub fn system_shortcuts(&self) -> Result<Vec<Shortcut>, Error> {
        self.system.system_shortcuts()
    }

    /// Sends the pressed keys to the recording of a shortcut until the returned value
    /// is dropped.
    pub fn record_keys(
        &self,
        keys: mpsc::UnboundedSender<KeyPress>,
    ) -> Result<Box<dyn Any>, Error> {
        self.system.record_keys(keys)
    }

    /// Replaces the size that a display reports. `None` restores the reported size.
    pub fn set_diagonal(
        &mut self,
        key: &DisplayKey,
        diagonal: Option<Diagonal>,
        cx: &mut Context<Self>,
    ) {
        settings::change(cx, |settings| match diagonal {
            Some(diagonal) => {
                settings.diagonals.insert(key.clone(), diagonal);
            }
            None => {
                settings.diagonals.remove(key);
            }
        });
        if !self.read_displays(cx) {
            refresh_later(cx);
        }
    }

    /// Makes texts as large on each display as on the reference display.
    pub fn match_text_sizes(&mut self, reference: &DisplayKey, cx: &mut Context<Self>) {
        let mut layout = self.layout();
        for (key, mode) in match_text_sizes(&self.displays, reference) {
            layout.set_mode(&key, mode);
        }
        self.change(layout, cx);
    }

    pub fn set_main(&mut self, key: &DisplayKey, cx: &mut Context<Self>) {
        let mut layout = self.layout();
        layout.set_main(key);
        self.change(layout, cx);
    }

    /// Exchanges the positions of two displays of the same model.
    pub fn swap_twins(&mut self, cx: &mut Context<Self>) {
        if let Some((first, second)) = self.twins() {
            let mut layout = self.layout();
            layout.swap(first, second);
            self.change(layout, cx);
        }
    }

    /// Shows the image of `source` on a display. `None` ends the mirroring.
    pub fn set_mirror(
        &mut self,
        key: &DisplayKey,
        source: Option<&DisplayKey>,
        cx: &mut Context<Self>,
    ) {
        let mut layout = self.layout();
        layout.set_mirror(key, source);
        self.change(layout, cx);
    }

    /// Shows a new arrangement. The user must confirm it, unless the settings
    /// turn the question off.
    ///
    /// Returns whether the displays have the arrangement now.
    pub fn change(&mut self, layout: Layout, cx: &mut Context<Self>) -> bool {
        if layout == self.layout() {
            return true;
        }
        if !cx.global::<Settings>().asks_before_keeping {
            // The end of a trial would replace the permanent arrangement.
            return self.revert(cx) && self.arrange(&layout, Lifetime::Permanent, cx);
        }
        let is_first = self.trial.is_none();
        if is_first {
            // The trial starts before the change, so the app never takes the new
            // arrangement for a confirmed one. A second change during the trial does
            // not replace the arrangement that the user confirmed last.
            self.trial = Some(Trial::new(self.layout(), now(cx)));
        }
        let is_accepted = self.arrange(&layout, Lifetime::UntilQuit, cx);
        let Some(trial) = &mut self.trial else {
            return is_accepted;
        };
        if is_accepted {
            // macOS can need some seconds for the change. The user cannot read the
            // question in this time.
            trial.ask_again(now(cx));
            cx.emit(Notice::TrialStarted);
        } else if is_first && trial.before().is_current(&self.displays) {
            self.trial = None;
        } else {
            self.revert(cx);
        }
        if self.trial.is_some() {
            self.count_down(cx);
        }
        cx.notify();
        is_accepted
    }

    /// Continues the trial in each second until it ends.
    fn count_down(&mut self, cx: &mut Context<Self>) {
        self.countdown = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SECOND).await;
                // The task ends itself here. Nothing drops it while it runs.
                if !this.update(cx, Self::tick).unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    /// Returns whether the trial continues.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let now = now(cx);
        if self.trial.as_mut().is_some_and(|trial| trial.tick(now)) {
            self.restore(cx);
        }
        cx.notify();
        self.trial.is_some()
    }

    /// Keeps the arrangement of the trial.
    pub fn keep(&mut self, cx: &mut Context<Self>) {
        self.read_displays(cx);
        if self.trial.is_none() || self.displays.is_empty() {
            return;
        }
        // The user confirms what the displays show. macOS can have selected other
        // values than the app requested.
        if self.arrange(&self.layout(), Lifetime::Permanent, cx) {
            self.has_new_displays = false;
            let brightness = mem::take(&mut self.trial_brightness);
            self.end_trial(cx);
            self.set_all_brightness(&brightness, cx);
        } else {
            self.revert(cx);
        }
    }

    /// Restores the arrangement before the trial.
    ///
    /// Returns whether no display has an arrangement without a confirmation. If
    /// macOS rejects the earlier arrangement, the trial continues, and the app tries
    /// again.
    pub fn revert(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(trial) = &mut self.trial else {
            return true;
        };
        trial.revert();
        self.restore(cx)
    }

    /// Makes the next step to the arrangement before the trial. Returns whether the
    /// trial ended.
    fn restore(&mut self, cx: &mut Context<Self>) -> bool {
        // A display can disconnect before the report of macOS.
        self.read_displays(cx);
        let Some(trial) = &mut self.trial else {
            return true;
        };
        let action = match trial.restore(&self.displays) {
            Action::Restore {
                layout,
                is_complete,
            } => self.try_to_restore(&layout, is_complete, cx),
            action => action,
        };
        let has_ended = action == Action::End;
        if has_ended {
            self.end_trial(cx);
            self.arrange_new_displays(cx);
        } else {
            cx.emit(Notice::TrialContinued);
            cx.notify();
        }
        has_ended
    }

    /// Requests the arrangement before the trial. After the last failure, macOS
    /// restores its permanent arrangement, which the trial did not change.
    fn try_to_restore(
        &mut self,
        layout: &Layout,
        is_complete: bool,
        cx: &mut Context<Self>,
    ) -> Action {
        // macOS has another permanent arrangement for other displays. A part of the
        // earlier arrangement must not replace it.
        let lifetime = if is_complete {
            Lifetime::Permanent
        } else {
            Lifetime::UntilQuit
        };
        let result = self.request(layout, lifetime, cx);
        let Some(trial) = &mut self.trial else {
            return Action::End;
        };
        let action = trial.on_result(result.is_ok());
        if let Err(error) = result {
            log::warn!("Cannot restore the earlier arrangement: {error}");
            // The message stays longer than the time until the next attempt.
            if trial.phase() == (Phase::Restoring { failures: 1 }) {
                cx.emit(Notice::Failed(error.to_string()));
            }
        }
        if action != Action::RestorePermanent {
            return action;
        }
        self.system.restore_permanent_arrangement();
        self.read_displays(cx);
        let Some(trial) = &mut self.trial else {
            return Action::End;
        };
        let action = trial.on_permanent(&self.displays);
        cx.emit(if action == Action::End {
            Notice::Recovered
        } else {
            Notice::Failed(NO_WAY_BACK.to_owned())
        });
        action
    }

    fn end_trial(&mut self, cx: &mut Context<Self>) {
        self.trial = None;
        self.trial_brightness.clear();
        cx.emit(Notice::TrialEnded);
        cx.notify();
    }

    /// Returns whether macOS accepted the arrangement. Explains a rejection to the
    /// user.
    fn arrange(&mut self, layout: &Layout, lifetime: Lifetime, cx: &mut Context<Self>) -> bool {
        let result = self.request(layout, lifetime, cx);
        if let Err(error) = &result {
            cx.emit(Notice::Failed(error.to_string()));
        }
        result.is_ok()
    }

    /// Requests an arrangement, and reads the displays again.
    fn request(
        &mut self,
        layout: &Layout,
        lifetime: Lifetime,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let result = self.system.arrange(layout, &self.displays, lifetime);
        self.read_displays(cx);
        result
    }

    /// Changes the brightness of a display. The value also replaces the brightness
    /// that waits for the end of the trial.
    pub fn set_brightness(&mut self, key: &DisplayKey, level: f32, cx: &mut Context<Self>) {
        self.trial_brightness
            .retain(|brightness| brightness.key != *key);
        replace_saved_dimming(key, level.clamp(0., 1.), cx);
        self.request_brightness(key, level, cx);
    }

    fn request_brightness(&mut self, key: &DisplayKey, level: f32, cx: &mut Context<Self>) {
        let level = level.clamp(0., 1.);
        // A display that connected now has no reading yet. The thread waits for
        // the display and then changes the brightness.
        self.worker.change(key.clone(), level);
        self.brightness_request_count += 1;
        let number = self.brightness_request_count;
        self.brightness_requests
            .insert(key.clone(), BrightnessRequest { level, number });
        if let Some(reading) = self.brightness.get_mut(key) {
            reading.level = Some(level);
            reading.last_change = LastChange::Accepted;
            cx.notify();
        }
        self.known_at.insert(key.clone(), now(cx));
        self.waiting_steps.remove(key);
        self.dimmed_before.insert(key.clone());
        self.save_dimming_later(cx);
    }

    /// Darkens the images that were dark when the app quit. The first reading of a
    /// display tells whether the app darkens its image.
    fn restore_dimming(&mut self, cx: &mut Context<Self>) {
        let images = self.brightness.values();
        let images = images.filter(|reading| reading.method == BrightnessMethod::Image);
        let keys: Vec<_> = images.map(|reading| reading.key.clone()).collect();
        for key in keys {
            let saved = cx.global::<Settings>().dimming.get(&key).copied();
            if self.dimmed_before.insert(key.clone())
                && let Some(level) = saved
            {
                // The user did not select the value now. The brightness of a desk
                // that waits for the end of the trial stays.
                self.request_brightness(&key, level.into(), cx);
            }
        }
    }

    fn save_dimming_later(&mut self, cx: &mut Context<Self>) {
        self.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            // The state exists until the app quits.
            let _ = this.update(cx, |this, cx| this.save_dimming(cx));
        }));
    }

    /// Saves which images of the connected displays are dark. Another method needs
    /// no saved value, because the display keeps its brightness itself. A dimming that
    /// macOS rejected keeps its saved value for the next attempt.
    fn save_dimming(&self, cx: &mut App) {
        settings::change(cx, |settings| {
            let readings = self.brightness.values();
            for reading in readings.filter(|reading| !lacks_dimming(reading)) {
                let level = reading
                    .level
                    .filter(|_| reading.method == BrightnessMethod::Image)
                    .and_then(DimmedLevel::new);
                match level {
                    Some(level) => settings.dimming.insert(reading.key.clone(), level),
                    None => settings.dimming.remove(&reading.key),
                };
            }
        });
    }

    /// Returns the current arrangement as a desk.
    pub fn as_desk(&self, id: u32, name: String) -> Desk {
        Desk {
            id,
            name,
            layout: self.layout(),
            brightness: self
                .brightness
                .values()
                .filter_map(|reading| {
                    Some(DisplayBrightness {
                        key: reading.key.clone(),
                        level: reading.level?,
                    })
                })
                .collect(),
            is_automatic: true,
            shortcut: None,
        }
    }

    /// Saves the current arrangement as a new desk. The function has no effect
    /// during a trial, because the app applies a desk without a question.
    pub fn save_desk(&self, name: String, cx: &mut App) {
        if self.trial.is_some() {
            return;
        }
        let id = cx.global::<Settings>().new_desk_id();
        let desk = self.as_desk(id, name);
        settings::change(cx, |settings| {
            settings.desks.push(desk);
            settings.display_names.extend(self.names());
        });
    }

    fn names(&self) -> impl Iterator<Item = (DisplayKey, String)> {
        self.labeled_displays()
            .map(|(display, label)| (display.key.clone(), label.to_owned()))
    }

    /// Replaces the arrangement of a desk with the current one. The function has no
    /// effect during a trial.
    pub fn update_desk(&self, id: u32, cx: &mut App) {
        if self.trial.is_some() {
            return;
        }
        let current = self.as_desk(id, String::new());
        settings::change(cx, |settings| {
            if let Some(desk) = settings.desks.iter_mut().find(|desk| desk.id == id) {
                desk.layout = current.layout;
                desk.brightness = current.brightness;
            }
            settings.display_names.extend(self.names());
        });
    }

    /// Applies a desk. The user confirmed the arrangement when they saved it, so
    /// the app does not ask again.
    ///
    /// Returns whether macOS accepted the arrangement. If not, the function explains
    /// the reason to the user and does not change the brightness.
    pub fn apply_desk(&mut self, desk: &Desk, cx: &mut Context<Self>) -> bool {
        self.has_new_displays = false;
        // If macOS rejects the desk, the displays must not keep an arrangement
        // without a confirmation.
        if desk.matches(&self.displays) && !self.revert(cx) {
            return false;
        }
        let Some(layout) = desk.layout_for(&self.displays) else {
            let message = format!("The displays of the desk {} are not connected", desk.name);
            cx.emit(Notice::Failed(message));
            return false;
        };
        if !self.arrange(&layout, Lifetime::Permanent, cx) {
            return false;
        }
        self.set_all_brightness(&desk.brightness, cx);
        true
    }

    fn set_all_brightness(&mut self, brightness: &[DisplayBrightness], cx: &mut Context<Self>) {
        for DisplayBrightness { key, level } in brightness {
            self.set_brightness(key, *level, cx);
        }
    }

    /// Applies the desk of the connected displays after the start of the app, if the
    /// settings permit it.
    ///
    /// The user can have changed the arrangement after they saved the desk. The app
    /// therefore asks, as after a change in the panel. The brightness waits for the
    /// answer.
    pub fn apply_desk_at_start(&mut self, cx: &mut Context<Self>) {
        let settings = cx.global::<Settings>();
        if !settings.applies_desk_at_start {
            return;
        }
        let Some(desk) = desk_for(&settings.desks, &self.displays).cloned() else {
            return;
        };
        let layout = desk.layout_for(&self.displays);
        if !layout.is_some_and(|layout| self.change(layout, cx)) {
            return;
        }
        if self.trial.is_some() {
            self.trial_brightness = desk.brightness;
        } else {
            self.set_all_brightness(&desk.brightness, cx);
        }
        cx.emit(Notice::Restored(desk.name));
    }

    /// Reads the displays again after macOS reported a change. If other displays
    /// are connected now, the function arranges them.
    ///
    /// If macOS did not report the displays at the start of the app, the first report
    /// continues the start. It is no connection of other displays.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.read_displays(cx) {
            refresh_later(cx);
            return;
        }
        let before = mem::replace(&mut self.connected, identifiers(&self.displays));
        // A display that reconnects quickly can keep its key and get another
        // identifier. The thread then needs a new control for it.
        if self.connected != before {
            self.worker.connect(self.displays.clone());
        }
        self.restore_images();
        let has_other_displays = !self.connected.keys().eq(before.keys());
        let is_first_reading = mem::take(&mut self.waits_for_first_reading);
        match &mut self.trial {
            // The displays were connected before the start of the app.
            None if is_first_reading => {
                self.has_new_displays = false;
                self.apply_desk_at_start(cx);
            }
            None => self.arrange_new_displays(cx),
            Some(trial) => {
                if trial.on_report(has_other_displays) {
                    self.restore(cx);
                } else {
                    cx.emit(Notice::TrialContinued);
                }
            }
        }
    }

    /// Arranges the displays after another display connected or disconnected. macOS
    /// has its own arrangement for them.
    ///
    /// Displays that return after a short gap get the arrangement that they had. It
    /// can be newer than their desk.
    fn arrange_new_displays(&mut self, cx: &mut Context<Self>) {
        if self.displays.is_empty() || !mem::take(&mut self.has_new_displays) {
            return;
        }
        let earlier = self.reconnections.take(&self.displays, now(cx));
        let desk = desk_for(&cx.global::<Settings>().desks, &self.displays).cloned();
        match (earlier, desk) {
            (Some(earlier), desk) if earlier.is_recent || desk.is_none() => {
                if !earlier.layout.is_current(&self.displays) && self.permits_arrangement(cx) {
                    self.arrange(&earlier.layout, Lifetime::Permanent, cx);
                }
            }
            (_, Some(desk)) => {
                if self.permits_arrangement(cx) && self.apply_desk(&desk, cx) {
                    cx.emit(Notice::Restored(desk.name));
                }
            }
            (_, None) => {}
        }
    }

    /// Returns whether the app can arrange the connected displays without a request
    /// of the user. A mode can disconnect a display, which would never end.
    fn permits_arrangement(&mut self, cx: &mut Context<Self>) -> bool {
        let is_permitted = self.reconnections.permits(&self.displays, now(cx));
        if !is_permitted {
            cx.emit(Notice::Failed(REPEATED_CONNECTION.to_owned()));
        }
        is_permitted
    }

    /// Reads the displays. Returns false and changes nothing if macOS does not
    /// report them.
    fn read_displays(&mut self, cx: &mut Context<Self>) -> bool {
        let displays = match named_displays(&*self.system, cx) {
            Ok(displays) => displays,
            Err(error) => {
                log::warn!("{error}");
                return false;
            }
        };
        if !self.layout().matches(&displays) {
            self.has_new_displays = true;
            let confirmed = match &self.trial {
                Some(trial) => trial.before().for_displays(&self.displays),
                None => self.layout(),
            };
            self.reconnections
                .remember(confirmed, self.trial.is_some(), now(cx));
        }
        self.labels = labels(&displays);
        self.displays = displays;
        cx.notify();
        true
    }

    fn on_readings(&mut self, readings: Vec<Reading>, cx: &mut Context<Self>) {
        self.brightness.clear();
        for mut reading in readings {
            let request = self.brightness_requests.get(&reading.key);
            match request.filter(|request| request.number > reading.changes) {
                // The slider must not return to the value before the request. The
                // answer belongs to an earlier request.
                Some(request) => {
                    reading.level = reading.level.map(|_| request.level);
                    reading.last_change = LastChange::Accepted;
                }
                None => {
                    self.brightness_requests.remove(&reading.key);
                }
            }
            self.known_at.insert(reading.key.clone(), now(cx));
            self.brightness.insert(reading.key.clone(), reading);
        }
        self.restore_dimming(cx);
        // The next reading can start another attempt. An attempt for each rejection
        // would never end.
        for reading in self
            .brightness
            .values()
            .filter(|reading| lacks_dimming(reading))
        {
            self.dimmed_before.remove(&reading.key);
        }
        for (key, steps) in mem::take(&mut self.waiting_steps) {
            self.apply_steps(&key, &steps, cx);
        }
        self.save_dimming_later(cx);
        cx.notify();
    }

    /// Runs the command of a shortcut.
    pub fn run(&mut self, command: Command, cx: &mut Context<Self>) {
        let display = match command {
            Command::MatchTextSizes => self.main_display(),
            _ => self.display_with_pointer(),
        };
        let Some(display) = display else {
            return;
        };
        let key = display.key.clone();
        match command {
            Command::MatchTextSizes => self.match_text_sizes(&key, cx),
            Command::LargerText | Command::SmallerText => {
                let has_larger_text = command == Command::LargerText;
                if let Some(size) = display.next_size(has_larger_text) {
                    self.set_size(&key, size, cx);
                }
            }
            Command::Brighter => self.step_brightness(&key, BRIGHTNESS_STEP, cx),
            Command::Darker => self.step_brightness(&key, -BRIGHTNESS_STEP, cx),
        }
    }

    /// Changes the brightness by a step. If the last known value is too old, the app
    /// first reads the current one, and collects the steps until then.
    pub(crate) fn step_brightness(&mut self, key: &DisplayKey, step: f32, cx: &mut Context<Self>) {
        if let Some(steps) = self.waiting_steps.get_mut(key) {
            steps.push(step);
            return;
        }
        let known_at = self.known_at.get(key);
        let is_fresh = known_at.is_some_and(|time| now(cx).duration_since(*time) < FRESH_TIME);
        // Only the app darkens an image.
        let is_image = self
            .brightness(key)
            .is_some_and(|reading| reading.method == BrightnessMethod::Image);
        if is_fresh || is_image {
            self.apply_steps(key, &[step], cx);
        } else {
            self.waiting_steps.insert(key.clone(), vec![step]);
            self.worker.measure();
        }
    }

    /// Changes the brightness by several steps with one request. A display that does
    /// not answer has no brightness, and the steps have no effect.
    fn apply_steps(&mut self, key: &DisplayKey, steps: &[f32], cx: &mut Context<Self>) {
        let requested = self.brightness_requests.get(key);
        let level = requested
            .map(|request| request.level)
            .or_else(|| self.brightness(key)?.level);
        if let Some(level) = level {
            // Each step ends at the limits, as with separate requests.
            let level = steps
                .iter()
                .fold(level, |level, step| (level + step).clamp(0., 1.));
            self.set_brightness(key, level, cx);
        }
    }

    /// Runs the command of another program.
    ///
    /// Returns a message for the user if the command has no effect.
    pub fn handle_request(
        &mut self,
        request: Request,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        match request {
            Request::ApplyDesk(name) => {
                let desks = &cx.global::<Settings>().desks;
                let desk = desks
                    .iter()
                    .find(|desk| desk.name.eq_ignore_ascii_case(&name))
                    .cloned()
                    .ok_or_else(|| format!("You have no desk with the name {name}"))?;
                self.apply_desk(&desk, cx);
            }
            Request::MatchTextSizes(reference) => {
                let key = self.find(&reference)?.key.clone();
                self.match_text_sizes(&key, cx);
            }
            Request::SetWidth { display, width } => {
                let display = self.find(&display)?;
                let size = display
                    .sizes(narabe_core::SizeRange::Recommended)
                    .into_iter()
                    .find(|size| size.width == width)
                    .ok_or_else(|| format!("The display has no size with the width {width}"))?;
                let key = display.key.clone();
                self.set_size(&key, size, cx);
            }
            Request::NextSize {
                display,
                has_larger_text,
            } => {
                let display = self.find(&display)?;
                let key = display.key.clone();
                if let Some(size) = display.next_size(has_larger_text) {
                    self.set_size(&key, size, cx);
                }
            }
            Request::SetBrightness { display, percent } => {
                let keys: Vec<DisplayKey> = match display {
                    Some(display) => vec![self.find(&display)?.key.clone()],
                    // The address can start the app, which then has no reading yet.
                    // The thread keeps each change until it knows the method.
                    None => {
                        let displays = self.displays.iter();
                        displays.map(|display| display.key.clone()).collect()
                    }
                };
                for key in keys {
                    self.set_brightness(&key, f32::from(percent) / 100., cx);
                }
            }
        }
        Ok(())
    }

    fn find(&self, name: &DisplayName) -> Result<&Display, String> {
        match name {
            DisplayName::Main => self.main_display(),
            DisplayName::BuiltIn => self.displays.iter().find(|display| display.is_builtin),
            DisplayName::Label(name) => self
                .labeled_displays()
                .find(|(_, label)| label.eq_ignore_ascii_case(name))
                .map(|(display, _)| display),
        }
        .ok_or_else(|| "The display is not connected".to_owned())
    }
}

/// Replaces the saved dimming of a display with the choice of the user. If macOS
/// rejects the choice, the next attempt must not use the earlier value.
fn replace_saved_dimming(key: &DisplayKey, level: f32, cx: &mut App) {
    settings::change(cx, |settings| {
        if let Entry::Occupied(mut saved) = settings.dimming.entry(key.clone()) {
            match DimmedLevel::new(level) {
                Some(level) => {
                    saved.insert(level);
                }
                None => {
                    saved.remove();
                }
            }
        }
    });
}

/// Returns whether macOS rejected the dimming of an image that is not dark.
fn lacks_dimming(reading: &Reading) -> bool {
    reading.method == BrightnessMethod::Image
        && reading.last_change == LastChange::Rejected
        && reading.level.and_then(DimmedLevel::new).is_none()
}

fn identifiers(displays: &[Display]) -> BTreeMap<DisplayKey, u32> {
    let displays = displays.iter();
    displays
        .map(|display| (display.key.clone(), display.id))
        .collect()
}

/// Returns the time of the executor. The tests control it.
fn now(cx: &App) -> Instant {
    cx.background_executor().now()
}

/// Reads the displays again after a failure. macOS can send no other report.
fn refresh_later(cx: &mut Context<Desktop>) {
    cx.spawn(async |this, cx| {
        cx.background_executor().timer(SECOND).await;
        this.update(cx, Desktop::refresh)
    })
    .detach();
}

/// Reads the displays, and remembers their names for the time in which macOS does
/// not report them. A size that the user entered replaces the reported size.
fn named_displays(system: &dyn System, cx: &mut App) -> Result<Vec<Display>, Error> {
    let mut displays = system.displays()?;
    settings::change(cx, |settings| {
        let named = displays.iter().filter(|display| !display.name.is_empty());
        let names = named.map(|display| (display.key.clone(), display.name.clone()));
        settings.model_names.extend(names);
    });
    let settings = cx.global::<Settings>();
    complete_names(&mut displays, &settings.model_names);
    for display in &mut displays {
        if let Some(diagonal) = settings.diagonals.get(&display.key) {
            display.set_diagonal(*diagonal);
        }
    }
    Ok(displays)
}

#[cfg(test)]
mod tests;
