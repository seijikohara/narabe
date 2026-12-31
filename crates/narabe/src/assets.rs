//! Icons that are part of the executable.

use std::borrow::Cow;

use gpui_kit::{AssetSource, SharedString};

/// Defines the icons and the files that contain them.
macro_rules! icons {
    ($($name:ident => $file:literal),+ $(,)?) => {
        /// An icon of the user interface.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon {
            $($name),+
        }

        impl Icon {
            const FILES: &[(&str, &[u8])] = &[
                $(($file, include_bytes!(concat!("../assets/", $file)))),+
            ];

            pub fn path(self) -> SharedString {
                match self {
                    $(Self::$name => $file.into()),+
                }
            }
        }
    };
}

icons! {
    Check => "icons/check.svg",
    ChevronDown => "icons/chevron-down.svg",
    Display => "icons/display.svg",
    Identify => "icons/identify.svg",
    Laptop => "icons/laptop.svg",
    Match => "icons/match.svg",
    Plus => "icons/plus.svg",
    Power => "icons/power.svg",
    Settings => "icons/settings.svg",
    Sun => "icons/sun.svg",
    Swap => "icons/swap.svg",
    Trash => "icons/trash.svg",
}

/// Supplies the embedded files to GPUI.
#[derive(Clone, Copy, Debug)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        Ok(Icon::FILES
            .iter()
            .find(|(file, _)| *file == path)
            .map(|&(_, content)| Cow::Borrowed(content)))
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        Ok(Icon::FILES
            .iter()
            .filter(|(file, _)| file.starts_with(path))
            .map(|&(file, _)| file.into())
            .collect())
    }
}
