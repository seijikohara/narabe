//! Commands from scripts and other apps in the form of an address.
//!
//! | Address | Effect |
//! | --- | --- |
//! | `narabe://desk?name=Office` | Applies a saved desk |
//! | `narabe://match` | Makes texts as large on each display as on the main display |
//! | `narabe://match?reference=builtin` | Uses another display as the reference |
//! | `narabe://size?display=main&width=1920` | Changes the size of the desktop |
//! | `narabe://size?display=main&text=larger` | Selects the next larger or smaller text |
//! | `narabe://brightness?level=40` | Changes the brightness of all displays, in percent |
//! | `narabe://brightness?display=builtin&level=40` | Changes the brightness of one display |
//!
//! A display is `main`, `builtin`, or the name that the app shows.

use std::{ops::RangeInclusive, str::FromStr};

const SCHEME: &str = "narabe://";
/// The brightness in percent at which a display is as bright as possible.
const MAXIMUM_PERCENT: u8 = 100;

/// A command from another program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Applies the desk with this name.
    ApplyDesk(String),
    /// Makes texts as large on each display as on the reference display.
    MatchTextSizes(DisplayName),
    /// Selects the recommended size with this width in points.
    SetWidth {
        /// The display.
        display: DisplayName,
        /// The width in points.
        width: u32,
    },
    /// Selects the next recommended size.
    NextSize {
        /// The display.
        display: DisplayName,
        /// Whether the text becomes larger.
        has_larger_text: bool,
    },
    /// Changes the brightness.
    SetBrightness {
        /// The display. `None` selects all displays.
        display: Option<DisplayName>,
        /// The brightness from 0 to 100.
        percent: u8,
    },
}

/// The name of a display in a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisplayName {
    /// The main display.
    Main,
    /// The display of the Mac.
    BuiltIn,
    /// The display with this label. See [`crate::labels`].
    Label(String),
}

/// Explains why an address is not a command. The app shows the text without an
/// addition, so it starts with a capital letter.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RequestError {
    /// The address has another scheme or an unknown command.
    #[error("{0} is not a command of Narabe")]
    UnknownCommand(String),
    /// A part after the question mark is unknown.
    #[error("The option {0} is unknown")]
    UnknownOption(String),
    /// An option occurs twice, or two options exclude each other.
    #[error("The option {0} conflicts with another option")]
    ConflictingOption(String),
    /// The command needs another option.
    #[error("The option {0} is missing")]
    MissingOption(&'static str),
    /// A value has the wrong format.
    #[error("The value {value} of the option {option} is not valid")]
    InvalidValue {
        /// The name of the option.
        option: String,
        /// The value.
        value: String,
    },
}

impl Request {
    /// Reads an address that starts with `narabe://`.
    ///
    /// # Errors
    ///
    /// Returns an error if the address is not a complete command. The app must
    /// not guess the intention of a script.
    pub fn from_url(url: &str) -> Result<Self, RequestError> {
        let unknown_command = || RequestError::UnknownCommand(url.to_owned());
        let address = url.strip_prefix(SCHEME).ok_or_else(unknown_command)?;
        let (command, query) = match address.split_once('?') {
            Some((command, query)) => (command, Some(query)),
            None => (address, None),
        };
        match command {
            "desk" => {
                let [name] = options(query, ["name"])?;
                Ok(Self::ApplyDesk(required(name, "name")?))
            }
            "match" => {
                let [reference] = options(query, ["reference"])?;
                let reference = reference.map_or(DisplayName::Main, DisplayName::new);
                Ok(Self::MatchTextSizes(reference))
            }
            "size" => {
                let [display, width, text] = options(query, ["display", "width", "text"])?;
                let display = DisplayName::new(required(display, "display")?);
                match (width, text) {
                    (Some(_), Some(_)) => Err(RequestError::ConflictingOption("text".to_owned())),
                    (width, None) => Ok(Self::SetWidth {
                        display,
                        width: number(&required(width, "width")?, "width", 1..=u32::MAX)?,
                    }),
                    (None, Some(text)) => Ok(Self::NextSize {
                        display,
                        has_larger_text: match text.as_str() {
                            "larger" => true,
                            "smaller" => false,
                            _ => return Err(invalid("text", &text)),
                        },
                    }),
                }
            }
            "brightness" => {
                let [display, level] = options(query, ["display", "level"])?;
                Ok(Self::SetBrightness {
                    display: display.map(DisplayName::new),
                    percent: number(&required(level, "level")?, "level", 0..=MAXIMUM_PERCENT)?,
                })
            }
            _ => Err(unknown_command()),
        }
    }
}

impl DisplayName {
    fn new(name: String) -> Self {
        match name.as_str() {
            "main" => Self::Main,
            "builtin" => Self::BuiltIn,
            _ => Self::Label(name),
        }
    }
}

/// Reads the part of an address after the question mark. Returns the values in
/// the order of `names`.
fn options<const COUNT: usize>(
    query: Option<&str>,
    names: [&str; COUNT],
) -> Result<[Option<String>; COUNT], RequestError> {
    let mut values = [const { None }; COUNT];
    for option in query.iter().flat_map(|query| query.split('&')) {
        let (name, value) = option.split_once('=').unwrap_or((option, ""));
        let index = names
            .iter()
            .position(|known| *known == name)
            .ok_or_else(|| RequestError::UnknownOption(name.to_owned()))?;
        let text = decode(value)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| invalid(name, value))?;
        if values[index].replace(text).is_some() {
            return Err(RequestError::ConflictingOption(name.to_owned()));
        }
    }
    Ok(values)
}

fn required(value: Option<String>, option: &'static str) -> Result<String, RequestError> {
    value.ok_or(RequestError::MissingOption(option))
}

fn invalid(option: &str, value: &str) -> RequestError {
    RequestError::InvalidValue {
        option: option.to_owned(),
        value: value.to_owned(),
    }
}

/// Reads a number that contains only digits. The parser of the standard library
/// also accepts a plus sign.
fn number<Number: FromStr + PartialOrd>(
    text: &str,
    option: &str,
    range: RangeInclusive<Number>,
) -> Result<Number, RequestError> {
    let has_only_digits = text.bytes().all(|byte| byte.is_ascii_digit());
    let number = text.parse().ok().filter(|number| range.contains(number));
    number
        .filter(|_| has_only_digits)
        .ok_or_else(|| invalid(option, text))
}

/// Replaces each percent sign and its two hexadecimal digits with a byte.
///
/// Returns `None` if the digits are missing or if the result is not UTF-8.
fn decode(text: &str) -> Option<String> {
    let mut parts = text.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let (digits, rest) = part.split_at_checked(2)?;
        // The parser also accepts a plus sign.
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        bytes.push(u8::from_str_radix(digits, 16).ok()?);
        bytes.extend(rest.as_bytes());
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_a_command() {
        let label = |text: &str| DisplayName::Label(text.to_owned());
        for (url, request) in [
            (
                "narabe://desk?name=Office",
                Request::ApplyDesk("Office".to_owned()),
            ),
            (
                "narabe://desk?name=%E8%87%AA%E5%AE%85%201%2B1%26%3d100%25",
                Request::ApplyDesk("自宅 1+1&=100%".to_owned()),
            ),
            ("narabe://match", Request::MatchTextSizes(DisplayName::Main)),
            (
                "narabe://match?reference=builtin",
                Request::MatchTextSizes(DisplayName::BuiltIn),
            ),
            (
                "narabe://size?display=main&width=1920",
                Request::SetWidth {
                    display: DisplayName::Main,
                    width: 1920,
                },
            ),
            (
                "narabe://size?text=larger&display=Aoba%2027U%20(left)",
                Request::NextSize {
                    display: label("Aoba 27U (left)"),
                    has_larger_text: true,
                },
            ),
            (
                "narabe://size?display=main&text=smaller",
                Request::NextSize {
                    display: DisplayName::Main,
                    has_larger_text: false,
                },
            ),
            (
                "narabe://brightness?level=0",
                Request::SetBrightness {
                    display: None,
                    percent: 0,
                },
            ),
            (
                "narabe://brightness?display=builtin&level=100",
                Request::SetBrightness {
                    display: Some(DisplayName::BuiltIn),
                    percent: 100,
                },
            ),
        ] {
            assert_eq!(Request::from_url(url), Ok(request), "{url}");
        }
    }

    #[test]
    fn an_unknown_command_is_an_error() {
        for url in [
            "",
            "narabe:desk?name=Office",
            "https://desk?name=Office",
            "narabe://",
            "narabe://Desk?name=Office",
            "narabe://desks?name=Office",
        ] {
            let error = RequestError::UnknownCommand(url.to_owned());
            assert_eq!(Request::from_url(url), Err(error));
        }
    }

    #[test]
    fn an_unknown_or_repeated_option_is_an_error() {
        let unknown = |option: &str| RequestError::UnknownOption(option.to_owned());
        let conflict = |option: &str| RequestError::ConflictingOption(option.to_owned());
        for (options, error) in [
            ("match?display=main", unknown("display")),
            ("match?", unknown("")),
            ("desk?name=Office&", unknown("")),
            ("desk?name=Office&name=Home", conflict("name")),
            ("size?display=main&width=1920&text=larger", conflict("text")),
        ] {
            let url = format!("narabe://{options}");
            assert_eq!(Request::from_url(&url), Err(error), "{url}");
        }
    }

    #[test]
    fn each_text_of_an_error_is_a_sentence() {
        for (options, text) in [
            ("match?display=main", "The option display is unknown"),
            (
                "desk?name=Office&name=Home",
                "The option name conflicts with another option",
            ),
            ("desk", "The option name is missing"),
            (
                "brightness?level=101",
                "The value 101 of the option level is not valid",
            ),
        ] {
            let error = Request::from_url(&format!("narabe://{options}")).unwrap_err();
            assert_eq!(error.to_string(), text);
        }
    }

    #[test]
    fn a_missing_option_is_an_error() {
        for (options, option) in [
            ("desk", "name"),
            ("size?width=1920", "display"),
            ("size?display=main", "width"),
            ("brightness?display=main", "level"),
        ] {
            let url = format!("narabe://{options}");
            let error = RequestError::MissingOption(option);
            assert_eq!(Request::from_url(&url), Err(error), "{url}");
        }
    }

    #[test]
    fn a_wrong_value_is_an_error() {
        for (options, option, value) in [
            ("desk?name", "name", ""),
            ("desk?name=", "name", ""),
            ("desk?name=100%", "name", "100%"),
            ("desk?name=%4", "name", "%4"),
            ("desk?name=%+4", "name", "%+4"),
            ("desk?name=%E8%87", "name", "%E8%87"),
            ("desk?name=%自", "name", "%自"),
            ("size?display=main&width=0", "width", "0"),
            ("size?display=main&width=-1", "width", "-1"),
            ("size?display=main&width=+1", "width", "+1"),
            (
                "size?display=main&width=99999999999",
                "width",
                "99999999999",
            ),
            ("size?display=main&text=Larger", "text", "Larger"),
            ("brightness?level=101", "level", "101"),
            ("brightness?level=256", "level", "256"),
            ("brightness?level=40.5", "level", "40.5"),
        ] {
            let url = format!("narabe://{options}");
            assert_eq!(
                Request::from_url(&url),
                Err(invalid(option, value)),
                "{url}"
            );
        }
    }
}
