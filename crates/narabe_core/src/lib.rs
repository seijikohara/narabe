//! The displays of a Mac and the rules for their arrangement.
//!
//! This crate is pure. It calls no function of macOS, so each rule has a test
//! that needs no display.

#![forbid(unsafe_code)]

pub mod ddc;
mod desk;
mod diagonal;
mod display;
mod layout;
mod names;
mod reconnection;
mod request;
mod sizes;
mod trial;

pub use desk::{Desk, DisplayBrightness, desk_for};
pub use diagonal::{Diagonal, LengthUnit};
pub use display::{
    DesktopSize, Display, DisplayKey, Mode, ModeKey, PhysicalSize, Placement, RefreshRate,
};
pub use layout::{Layout, Point, Rect, Side};
pub use names::{complete_names, labels};
pub use reconnection::{Earlier, GAP_TIME, MAXIMUM_REPETITIONS, REPETITION_TIME, Reconnections};
pub use request::{DisplayName, Request, RequestError};
pub use sizes::{SizeRange, match_text_sizes};
pub use trial::{Action, Phase, RESTORE_ATTEMPTS, TRIAL_TIME, Trial};
