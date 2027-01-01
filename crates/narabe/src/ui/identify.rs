//! The number and the name of each display, in its middle.
//!
//! The library has no component that appears on several displays.

use std::time::Duration;

use gpui_kit::{
    App, Bounds, Context, FontWeight, Global, Pixels, Render, Role, SharedString, Size, Task,
    Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    component::ActiveTheme as _, div, point, prelude::*, px, size,
};
use narabe_macos::NativeWindow;

use crate::{
    desktop::Desktop,
    theme::{TITLE, tabular_digits},
    ui::components::{caption, floating},
    windows,
};

pub const SIZE: Size<Pixels> = size(px(340.), px(216.));
/// The space for the shadow around the sign.
const MARGIN: Pixels = px(20.);
/// The number is readable from the usual distance to a desk.
const NUMBER_SIZE: Pixels = px(88.);
const DURATION: Duration = Duration::from_secs(3);

/// The signs that are visible now.
#[derive(Default)]
struct Open {
    windows: Vec<WindowHandle<Sign>>,
    task: Option<Task<()>>,
}

impl Global for Open {}

/// The sign of one display.
pub struct Sign {
    pub number: usize,
    pub name: SharedString,
    pub size: SharedString,
}

/// Shows the signs for some seconds. A display that mirrors another display has
/// no windows and therefore no sign.
pub fn show(cx: &mut App) {
    close(cx);
    let desktop = Desktop::shared(cx).read(cx);
    let signs: Vec<_> = desktop
        .labeled_displays()
        .map(|(display, label)| {
            let sign = Sign {
                number: desktop.number(&display.key).unwrap_or_default(),
                name: label.to_owned().into(),
                size: display.placement.mode.size.to_string().into(),
            };
            (display.id, sign)
        })
        .collect();
    for (id, sign) in signs {
        if let Some(display) = windows::display(id, cx) {
            open(display, sign, cx);
        }
    }
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(DURATION).await;
        cx.update(close_windows);
    });
    cx.default_global::<Open>().task = Some(task);
}

fn close(cx: &mut App) {
    cx.default_global::<Open>().task = None;
    close_windows(cx);
}

fn close_windows(cx: &mut App) {
    for window in std::mem::take(&mut cx.default_global::<Open>().windows) {
        windows::close(window, cx);
    }
}

fn open(display_id: gpui_kit::DisplayId, sign: Sign, cx: &mut App) {
    let available = windows::display_size(Some(display_id), cx);
    let origin = point(
        (available.width - SIZE.width) / 2.,
        (available.height - SIZE.height) / 2.,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, SIZE))),
        titlebar: None,
        kind: WindowKind::PopUp,
        display_id: Some(display_id),
        is_movable: false,
        is_resizable: false,
        show: false,
        focus: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    };
    let window = cx.open_window(options, |_, cx| cx.new(|_| sign));
    cx.spawn(async move |cx| {
        let window = match window.await {
            Ok(window) => window,
            Err(error) => {
                log::error!("Cannot show the number of a display: {error}");
                return;
            }
        };
        cx.update(|cx| cx.default_global::<Open>().windows.push(window));
        let native = window.update(cx, |_, window, _| NativeWindow::new(window));
        if let Ok(Some(native)) = native {
            native.float_above_windows();
        }
    })
    .detach();
}

impl Render for Sign {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sign")
            .role(Role::Status)
            .aria_label(format!(
                "Display {}, {}, {}",
                self.number, self.name, self.size
            ))
            .size_full()
            .p(MARGIN)
            .child(
                floating(cx)
                    .size_full()
                    .rounded(px(10.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .px_4()
                    .font_features(tabular_digits())
                    .child(
                        div()
                            .text_size(NUMBER_SIZE)
                            .line_height(NUMBER_SIZE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().primary)
                            .child(self.number.to_string()),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.name.clone()),
                    )
                    .child(caption(self.size.clone(), cx)),
            )
    }
}
