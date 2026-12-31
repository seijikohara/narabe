//! A short message at the lower edge of the display.
//!
//! The notifications of the library need an open window. The app usually has none
//! when a shortcut or an address causes a message.

use std::{fmt::Display, time::Duration};

use gpui_kit::{
    App, Bounds, Context, Global, Render, SharedString, Task, Window, WindowBackgroundAppearance,
    WindowBounds, WindowHandle, WindowKind, WindowOptions, div, point, prelude::*, px, size,
};
use narabe_macos::NativeWindow;

use crate::{theme::TITLE, ui::components::floating, windows};

const SIZE: gpui_kit::Size<gpui_kit::Pixels> = size(px(560.), px(64.));
/// The distance to the lower edge of the display.
const MARGIN: gpui_kit::Pixels = px(110.);
const DURATION: Duration = Duration::from_secs(4);
/// The user needs more time to read an error.
const ERROR_DURATION: Duration = Duration::from_secs(8);

/// The current message.
#[derive(Default)]
struct Current {
    window: Option<WindowHandle<Toast>>,
    task: Option<Task<()>>,
}

impl Global for Current {}

struct Toast(SharedString);

/// Shows a message for some seconds.
pub fn show(message: impl Into<SharedString>, cx: &mut App) {
    open(Toast(message.into()), DURATION, cx);
}

/// Shows why a command failed.
pub fn show_error(error: &(impl Display + ?Sized), cx: &mut App) {
    log::error!("{error}");
    open(Toast(error.to_string().into()), ERROR_DURATION, cx);
}

/// Removes the message.
pub fn dismiss(cx: &mut App) {
    let current = std::mem::take(cx.default_global::<Current>());
    if let Some(window) = current.window {
        windows::close(window, cx);
    }
}

fn open(toast: Toast, duration: Duration, cx: &mut App) {
    dismiss(cx);
    let display_id = windows::display_with_pointer(cx);
    let display = windows::display_size(display_id, cx);
    let origin = point(
        (display.width - SIZE.width) / 2.,
        display.height - SIZE.height - MARGIN,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, SIZE))),
        titlebar: None,
        kind: WindowKind::PopUp,
        display_id,
        is_movable: false,
        show: false,
        focus: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    };
    let window = cx.open_window(options, |_, cx| cx.new(|_| toast));
    let task = cx.spawn(async move |cx| {
        let window = match window.await {
            Ok(window) => window,
            Err(error) => {
                log::error!("Cannot show a message: {error}");
                return;
            }
        };
        cx.update(|cx| cx.default_global::<Current>().window = Some(window));
        let native = window.update(cx, |_, window, _| NativeWindow::new(window));
        if let Ok(Some(native)) = native {
            native.float_above_windows();
        }
        cx.background_executor().timer(duration).await;
        cx.update(|cx| {
            windows::close(window, cx);
            cx.default_global::<Current>().window = None;
        });
    });
    cx.default_global::<Current>().task = Some(task);
}

impl Render for Toast {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("toast")
            .role(gpui_kit::Role::Status)
            .aria_label(self.0.clone())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .on_click(|_, window, _| window.remove_window())
            .child(
                floating(cx)
                    .max_w(SIZE.width - px(32.))
                    .px_4()
                    .py_2()
                    .text_size(TITLE)
                    .child(self.0.clone()),
            )
    }
}
