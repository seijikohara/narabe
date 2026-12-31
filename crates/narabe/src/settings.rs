//! The settings and the desks that the app keeps between two starts.
//!
//! macOS stores them as JSON in the user defaults of the app.

use std::collections::BTreeMap;

use gpui_kit::{App, Global};
use narabe_core::{Desk, Diagonal, DisplayKey, Layout};
use narabe_macos::{Shortcut, read_text, write_text};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

const SETTINGS_KEY: &str = "Settings";
/// The key for a copy of settings that the app could not read completely. The
/// user can restore the lost parts from it.
const UNREADABLE_SETTINGS_KEY: &str = "UnreadableSettings";

/// A command with a shortcut that works in every app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Command {
    /// Makes texts as large on each display as on the main display.
    MatchTextSizes,
    /// Makes texts larger on the display with the pointer.
    LargerText,
    /// Makes texts smaller on the display with the pointer.
    SmallerText,
    /// Makes the display with the pointer brighter.
    Brighter,
    /// Makes the display with the pointer darker.
    Darker,
}

impl Command {
    pub const ALL: [Self; 5] = [
        Self::MatchTextSizes,
        Self::LargerText,
        Self::SmallerText,
        Self::Brighter,
        Self::Darker,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::MatchTextSizes => "Match text sizes",
            Self::LargerText => "Larger text",
            Self::SmallerText => "Smaller text",
            Self::Brighter => "Brighter",
            Self::Darker => "Darker",
        }
    }
}

/// What a shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutTarget {
    Command(Command),
    /// Applies the desk with this identifier.
    Desk(u32),
}

/// The brightness of an image that the app darkens, from 0 to less than 1.
///
/// The value is always in this range, also after the app reads it from the
/// settings. The image therefore stays visible.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "f32", into = "f32")]
pub struct DimmedLevel(f32);

impl DimmedLevel {
    /// Returns `None` if the image is not dark, or if the value is not a brightness.
    pub fn new(level: f32) -> Option<Self> {
        (0. ..1.).contains(&level).then_some(Self(level))
    }
}

impl TryFrom<f32> for DimmedLevel {
    type Error = String;

    fn try_from(level: f32) -> Result<Self, Self::Error> {
        Self::new(level).ok_or_else(|| format!("{level} is not the brightness of a dark image"))
    }
}

impl From<DimmedLevel> for f32 {
    fn from(level: DimmedLevel) -> Self {
        level.0
    }
}

/// The settings of the user.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Settings {
    /// Whether the app restores the earlier arrangement if the user does not
    /// confirm a change.
    pub asks_before_keeping: bool,
    /// Whether the app applies the desk of the connected displays when it starts.
    pub applies_desk_at_start: bool,
    pub desks: Vec<Desk>,
    /// The names of the displays in the desks. A disconnected display does not
    /// report its name.
    pub display_names: BTreeMap<DisplayKey, String>,
    /// The last name that each display reported. A display that mirrors another
    /// display does not report its name.
    pub model_names: BTreeMap<DisplayKey, String>,
    /// The sizes that the user entered. They replace the reported sizes.
    pub diagonals: BTreeMap<DisplayKey, Diagonal>,
    /// The brightness of the images that the app darkens. macOS restores the images
    /// when the app quits, so the app darkens them again after its next start.
    pub dimming: BTreeMap<DisplayKey, DimmedLevel>,
    /// The shortcuts of the commands. A command without an entry has none.
    pub shortcuts: BTreeMap<Command, String>,
    /// Whether the app explained its icon.
    pub knows_icon: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            asks_before_keeping: true,
            applies_desk_at_start: false,
            desks: Vec::new(),
            display_names: BTreeMap::new(),
            model_names: BTreeMap::new(),
            diagonals: BTreeMap::new(),
            dimming: BTreeMap::new(),
            shortcuts: BTreeMap::new(),
            knows_icon: false,
        }
    }
}

impl Global for Settings {}

impl Settings {
    /// Reads the settings from the user defaults of macOS. Returns also whether
    /// each saved part was readable.
    pub fn load() -> (Self, bool) {
        read_text(SETTINGS_KEY).map_or_else(
            || (Self::default(), true),
            |text| Self::restore(&text, write_text),
        )
    }

    /// Reads the settings from a text. `write` saves a text under a key.
    ///
    /// The next change replaces the saved text. If a part of it is not readable,
    /// the function therefore first saves a copy.
    fn restore(text: &str, mut write: impl FnMut(&str, &str)) -> (Self, bool) {
        let (settings, is_complete) = Self::parse(text);
        if !is_complete {
            write(UNREADABLE_SETTINGS_KEY, text);
            // The next start then reports no error for the same text.
            save_with(&settings, write);
        }
        (settings, is_complete)
    }

    /// Returns the readable parts of the settings, and whether each part was
    /// readable. The other parts have their defaults.
    fn parse(text: &str) -> (Self, bool) {
        let default = Self::default();
        let fields = match serde_json::from_str(text) {
            Ok(fields) => fields,
            Err(error) => {
                log::warn!("The saved settings are not readable: {error}");
                return (default, false);
            }
        };
        let mut reader = Reader {
            fields,
            is_complete: true,
        };
        let settings = Self {
            asks_before_keeping: reader
                .value("asks_before_keeping")
                .unwrap_or(default.asks_before_keeping),
            applies_desk_at_start: reader
                .value("applies_desk_at_start")
                .unwrap_or(default.applies_desk_at_start),
            desks: reader.list("desks", read_desk),
            display_names: reader.map("display_names"),
            model_names: reader.map("model_names"),
            diagonals: reader.map("diagonals"),
            dimming: reader.map("dimming"),
            shortcuts: reader.map("shortcuts"),
            knows_icon: reader.value("knows_icon").unwrap_or(default.knows_icon),
        };
        (settings, reader.is_complete)
    }

    /// Returns all shortcuts with their effect.
    pub fn all_shortcuts(&self) -> Vec<(Shortcut, ShortcutTarget)> {
        let commands = self
            .shortcuts
            .iter()
            .map(|(command, text)| (Some(text), ShortcutTarget::Command(*command)));
        let desks = self
            .desks
            .iter()
            .map(|desk| (desk.shortcut.as_ref(), ShortcutTarget::Desk(desk.id)));
        commands
            .chain(desks)
            .filter_map(|(text, target)| Some((text?.parse().ok()?, target)))
            .collect()
    }

    /// Changes a shortcut. Another command or desk with the same shortcut loses
    /// it.
    pub fn set_shortcut(&mut self, target: ShortcutTarget, shortcut: Option<Shortcut>) {
        let text = shortcut.map(|shortcut| shortcut.to_string());
        if text.is_some() {
            self.shortcuts
                .retain(|_, other| Some(&*other) != text.as_ref());
            for desk in &mut self.desks {
                if desk.shortcut == text {
                    desk.shortcut = None;
                }
            }
        }
        match (target, text) {
            (ShortcutTarget::Command(command), Some(text)) => {
                self.shortcuts.insert(command, text);
            }
            (ShortcutTarget::Command(command), None) => {
                self.shortcuts.remove(&command);
            }
            (ShortcutTarget::Desk(id), text) => {
                if let Some(desk) = self.desks.iter_mut().find(|desk| desk.id == id) {
                    desk.shortcut = text;
                }
            }
        }
    }

    /// Returns what a shortcut does.
    pub fn target(&self, shortcut: Shortcut) -> Option<ShortcutTarget> {
        self.all_shortcuts()
            .into_iter()
            .find(|(other, _)| *other == shortcut)
            .map(|(_, target)| target)
    }

    /// Returns the name of a command or a desk for the user.
    pub fn target_name(&self, target: ShortcutTarget) -> String {
        match target {
            ShortcutTarget::Command(command) => command.label().to_owned(),
            ShortcutTarget::Desk(id) => self
                .desks
                .iter()
                .find(|desk| desk.id == id)
                .map(|desk| desk.name.clone())
                .unwrap_or_default(),
        }
    }

    /// Returns whether another desk than `except` has the name. An address
    /// selects a desk by its name and ignores the case.
    pub fn has_desk_named(&self, name: &str, except: Option<u32>) -> bool {
        self.desks
            .iter()
            .any(|desk| Some(desk.id) != except && desk.name.eq_ignore_ascii_case(name.trim()))
    }

    /// Returns an identifier that no desk uses.
    pub fn new_desk_id(&self) -> u32 {
        self.desks.iter().map(|desk| desk.id).max().unwrap_or(0) + 1
    }
}

/// Reads a JSON object field by field, so that a wrong value affects only its own
/// field.
struct Reader {
    fields: Map<String, Value>,
    /// Whether each value until now was readable.
    is_complete: bool,
}

impl Reader {
    /// Returns a field. A missing field is not an error, because an older version
    /// did not save it.
    fn value<T: DeserializeOwned>(&mut self, name: &str) -> Option<T> {
        let value = self.fields.remove(name)?;
        self.check(name, serde_json::from_value(value))
    }

    /// Returns the readable items of a list. `read` returns an item, and whether
    /// each part of the item was readable.
    fn list<T>(
        &mut self,
        name: &str,
        read: impl Fn(Value) -> serde_json::Result<(T, bool)>,
    ) -> Vec<T> {
        let items: Vec<Value> = self.value(name).unwrap_or_default();
        items
            .into_iter()
            .filter_map(|item| {
                let (item, is_complete) = self.check(name, read(item))?;
                self.is_complete &= is_complete;
                Some(item)
            })
            .collect()
    }

    /// Returns the readable entries of an object.
    fn map<K: DeserializeOwned + Ord, V: DeserializeOwned>(
        &mut self,
        name: &str,
    ) -> BTreeMap<K, V> {
        let entries: Map<String, Value> = self.value(name).unwrap_or_default();
        entries
            .into_iter()
            .filter_map(|(key, value)| {
                let key = self.check(name, serde_json::from_value(Value::String(key)))?;
                Some((key, self.check(name, serde_json::from_value(value))?))
            })
            .collect()
    }

    fn check<T>(&mut self, name: &str, result: serde_json::Result<T>) -> Option<T> {
        result
            .inspect_err(|error| {
                log::warn!("A part of the saved {name} is not readable: {error}");
                self.is_complete = false;
            })
            .ok()
    }
}

/// Reads a desk, and returns whether each part of it was readable.
///
/// A desk has no use without its identifier, its name, and its arrangement. The
/// other fields have the defaults of a new desk.
fn read_desk(value: Value) -> serde_json::Result<(Desk, bool)> {
    #[derive(Deserialize)]
    struct Required {
        id: u32,
        name: String,
        layout: Layout,
    }
    let Required { id, name, layout } = Required::deserialize(&value)?;
    let mut reader = Reader {
        fields: serde_json::from_value(value)?,
        is_complete: true,
    };
    let desk = Desk {
        id,
        name,
        layout,
        brightness: reader.list("brightness", |item| {
            Ok((serde_json::from_value(item)?, true))
        }),
        is_automatic: reader.value("is_automatic").unwrap_or(true),
        shortcut: reader.value("shortcut").flatten(),
    };
    Ok((desk, reader.is_complete))
}

/// The usual effects of the shortcuts of macOS. macOS reports only the keys, so the
/// app uses the list for the names of the effects.
const STANDARD_USES: [(&str, &str); 11] = [
    ("⌘Space", "Spotlight"),
    ("⌥⌘Space", "the search in the Finder"),
    ("⌃Space", "the input sources"),
    ("⌃⌥Space", "the input sources"),
    ("⌃⌘Space", "the emoji and symbols"),
    ("⇧⌘3", "screenshots"),
    ("⇧⌘4", "screenshots"),
    ("⇧⌘5", "screenshots"),
    ("⌃⇧⌘3", "screenshots"),
    ("⌃⇧⌘4", "screenshots"),
    ("⌥⌘D", "the Dock"),
];

/// Returns what macOS does with a shortcut before the user changes it.
pub fn standard_use(shortcut: Shortcut) -> Option<&'static str> {
    let text = shortcut.to_string();
    STANDARD_USES
        .iter()
        .find(|(known, _)| *known == text)
        .map(|(_, effect)| *effect)
}

/// Changes the settings and saves them.
pub fn change(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let mut settings = cx.global::<Settings>().clone();
    change(&mut settings);
    if settings == *cx.global::<Settings>() {
        return;
    }
    save(&settings);
    cx.set_global(settings);
}

fn save(settings: &Settings) {
    // Tests and the pictures of the documentation must not replace the values of a
    // developer.
    if cfg!(any(test, feature = "fixtures")) {
        return;
    }
    save_with(settings, write_text);
}

fn save_with(settings: &Settings, mut write: impl FnMut(&str, &str)) {
    match serde_json::to_string(settings) {
        Ok(text) => write(SETTINGS_KEY, &text),
        Err(error) => log::error!("Cannot save the settings: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use narabe_core::DisplayBrightness;
    use serde_json::json;

    use super::*;
    use crate::fixtures;

    fn desk(id: u32) -> Desk {
        Desk {
            id,
            name: format!("Desk {id}"),
            layout: Layout::default(),
            brightness: Vec::new(),
            is_automatic: false,
            shortcut: None,
        }
    }

    #[test]
    fn settings_of_an_older_version_stay_readable() {
        let (settings, is_complete) = Settings::parse(r#"{"knows_icon":true}"#);
        assert!(is_complete);
        assert!(settings.knows_icon);
        assert!(settings.asks_before_keeping);
        assert!(!settings.applies_desk_at_start);
    }

    /// Returns settings with a value in each field.
    fn full_settings() -> Settings {
        let mut settings = fixtures::settings();
        settings.asks_before_keeping = false;
        settings.applies_desk_at_start = true;
        settings.model_names = settings.display_names.clone();
        settings.dimming = [fixtures::LEFT, fixtures::RIGHT]
            .map(|name| (fixtures::key(name), DimmedLevel::new(0.5).unwrap()))
            .into();
        settings.diagonals = [(fixtures::key(fixtures::LEFT), Diagonal::new(686.).unwrap())].into();
        settings.desks[0].brightness = vec![
            DisplayBrightness {
                key: fixtures::key(fixtures::LEFT),
                level: 0.25,
            },
            DisplayBrightness {
                key: fixtures::key(fixtures::RIGHT),
                level: 0.5,
            },
        ];
        settings
    }

    /// Returns the settings after a change of the saved text. The function also
    /// checks that the app keeps a copy of a text with an unreadable part.
    fn restore_changed(change: impl FnOnce(&mut Value)) -> Settings {
        let mut value = serde_json::to_value(full_settings()).unwrap();
        change(&mut value);
        let text = value.to_string();
        let mut saved = Vec::new();
        let (settings, is_complete) = Settings::restore(&text, |key, text| {
            saved.push((key.to_owned(), text.to_owned()));
        });
        assert!(!is_complete);
        let readable = serde_json::to_string(&settings).unwrap();
        assert_eq!(
            saved,
            [
                (UNREADABLE_SETTINGS_KEY.to_owned(), text),
                (SETTINGS_KEY.to_owned(), readable)
            ]
        );
        settings
    }

    #[test]
    fn readable_settings_need_no_copy() {
        let text = serde_json::to_string(&full_settings()).unwrap();
        let result = Settings::restore(&text, |key, _| panic!("the app saved {key}"));
        assert_eq!(result, (full_settings(), true));
    }

    #[test]
    fn unreadable_settings_stay_in_a_copy() {
        for text in ["", r#"{"desks":[{"id":1"#, "[]"] {
            let mut copies = Vec::new();
            let result = Settings::restore(text, |key, text| {
                if key == UNREADABLE_SETTINGS_KEY {
                    copies.push(text.to_owned());
                }
            });
            assert_eq!(result, (Settings::default(), false));
            assert_eq!(copies, [text]);
        }
    }

    #[test]
    fn a_wrong_value_affects_only_its_field() {
        let mut expected = full_settings();
        expected.asks_before_keeping = true;
        let settings = restore_changed(|value| value["asks_before_keeping"] = json!("no"));
        assert_eq!(settings, expected);

        let mut expected = full_settings();
        expected.desks.clear();
        assert_eq!(restore_changed(|value| value["desks"] = json!(1)), expected);
    }

    #[test]
    fn an_unknown_command_loses_only_its_own_shortcut() {
        let settings = restore_changed(|value| value["shortcuts"]["Rotate"] = json!("⌃⌥⌘R"));
        assert_eq!(settings, full_settings());

        let mut expected = full_settings();
        expected.shortcuts.remove(&Command::LargerText);
        let settings = restore_changed(|value| value["shortcuts"]["LargerText"] = json!(4));
        assert_eq!(settings, expected);
    }

    #[test]
    fn an_impossible_dimming_is_unreadable() {
        // A display must not stay dark because of a wrong value.
        for value in [
            json!(-0.1),
            json!(1.),
            json!(40),
            json!("dark"),
            json!(null),
        ] {
            let mut expected = full_settings();
            expected.dimming.remove(&fixtures::key(fixtures::LEFT));
            let settings = restore_changed(|settings| {
                settings["dimming"][fixtures::LEFT] = value;
            });
            assert_eq!(settings, expected);
        }
    }

    #[test]
    fn an_impossible_diagonal_is_unreadable() {
        for value in [json!(0), json!(-686), json!(1e9), json!("686")] {
            let mut expected = full_settings();
            expected.diagonals.clear();
            let settings = restore_changed(|settings| {
                settings["diagonals"][fixtures::LEFT] = value;
            });
            assert_eq!(settings, expected);
        }
    }

    #[test]
    fn a_desk_without_its_identity_does_not_affect_the_other_desks() {
        for field in ["id", "name", "layout"] {
            let settings = restore_changed(|value| {
                let desk = value["desks"][0].as_object_mut().unwrap();
                desk.remove(field);
            });
            assert_eq!(settings.desks, full_settings().desks[1..], "{field}");
        }
        let settings = restore_changed(|value| value["desks"][0] = json!("Studio"));
        assert_eq!(settings.desks, full_settings().desks[1..]);
    }

    #[test]
    fn a_wrong_value_of_a_desk_has_its_default() {
        let mut expected = full_settings();
        expected.desks[0].shortcut = None;
        expected.desks[0].brightness.remove(0);
        expected.desks[1].is_automatic = true;
        let settings = restore_changed(|value| {
            value["desks"][0]["shortcut"] = json!(["⌃⌥⌘1"]);
            value["desks"][0]["brightness"][0]["level"] = json!("dark");
            value["desks"][1]["is_automatic"] = json!("sometimes");
        });
        assert_eq!(settings, expected);
    }

    #[test]
    fn a_desk_of_another_version_is_readable() {
        let desk = json!({ "id": 7, "name": "Office", "layout": [], "rotation": 90 });
        let text = json!({ "desks": [desk] }).to_string();
        let (settings, is_complete) = Settings::parse(&text);
        assert!(is_complete);
        let expected = Desk {
            name: "Office".to_owned(),
            is_automatic: true,
            ..self::desk(7)
        };
        assert_eq!(settings.desks, [expected]);
    }

    #[test]
    fn each_shortcut_of_macos_is_a_shortcut() {
        for (text, _) in STANDARD_USES {
            let shortcut: Shortcut = text.parse().unwrap();
            assert!(standard_use(shortcut).is_some(), "{text}");
        }
        assert_eq!(standard_use("⌃⌥⌘M".parse().unwrap()), None);
    }

    #[test]
    fn a_name_belongs_to_one_desk() {
        let settings = Settings {
            desks: vec![desk(1), desk(2)],
            ..Settings::default()
        };
        assert!(settings.has_desk_named(" desk 1 ", None));
        assert!(settings.has_desk_named("Desk 1", Some(2)));
        assert!(!settings.has_desk_named("Desk 1", Some(1)));
        assert!(!settings.has_desk_named("Office", None));
    }

    #[test]
    fn a_shortcut_has_one_effect() {
        let mut settings = Settings {
            desks: vec![desk(1), desk(2)],
            ..Settings::default()
        };
        let shortcut: Shortcut = "⌥⇧⌘4".parse().unwrap();
        settings.set_shortcut(ShortcutTarget::Desk(1), Some(shortcut));
        settings.set_shortcut(ShortcutTarget::Command(Command::LargerText), Some(shortcut));
        assert_eq!(
            settings.all_shortcuts(),
            [(shortcut, ShortcutTarget::Command(Command::LargerText))]
        );
        settings.set_shortcut(ShortcutTarget::Desk(2), Some(shortcut));
        assert_eq!(
            settings.all_shortcuts(),
            [(shortcut, ShortcutTarget::Desk(2))]
        );
        settings.set_shortcut(ShortcutTarget::Desk(2), None);
        assert!(settings.all_shortcuts().is_empty());
        assert_eq!(settings.new_desk_id(), 3);
    }
}
