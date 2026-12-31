//! Renders the windows with synthetic displays and saves the images.
//!
//! The example uses the headless renderer of GPUI, so it needs no permission to
//! record the screen. It reads and changes no display of this Mac.
//!
//! ```sh
//! cargo run --example screenshots --features fixtures -- <directory>
//! ```
//!
//! With `--all` after the directory, the example also renders the states that the
//! documentation does not show.

use std::{fs::File, io::BufWriter, path::Path, sync::Arc, time::Duration};

use anyhow::{Context as _, Result};
use gpui_kit::{
    App, Entity, HeadlessAppContext, IntoElement, KeyDownEvent, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, Render, Size,
    Window, WindowAppearance, base::Root, component::ActiveTheme as _, div, prelude::*, px,
};
use image::{
    DynamicImage, RgbaImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use narabe::{
    actions,
    assets::Assets,
    brightness::Reading,
    desktop::Desktop,
    fixtures::{self, FakeMac},
    settings::Settings,
    theme,
    ui::{
        confirmation::{self, Confirmation},
        identify::{self, Sign},
        panel::{self, Panel},
        preferences::{self, Preferences, Tab},
        text_input,
    },
};
use narabe_core::{Display, Layout};

/// The time that the user has already needed for the answer in the picture.
const ANSWER_TIME: Duration = Duration::from_secs(4);

/// The number of pixels for each point in a picture.
const SCALE: f32 = 2.;

/// A step before the picture.
#[derive(Clone, Copy)]
enum Step {
    Press(Point<Pixels>),
    Move(Point<Pixels>, bool),
    Release(Point<Pixels>),
    Key(&'static str),
}

const fn at(x: f32, y: f32) -> Point<Pixels> {
    Point { x: px(x), y: px(y) }
}

fn click(position: Point<Pixels>) -> Vec<Step> {
    vec![
        Step::Move(position, false),
        Step::Press(position),
        Step::Release(position),
    ]
}

/// The state of the app in a picture.
struct Scene {
    displays: Vec<Display>,
    readings: Vec<Reading>,
    settings: Settings,
    appearance: WindowAppearance,
    /// Whether macOS accepts the arrangement before a trial again.
    has_way_back: bool,
}

impl Scene {
    fn new(appearance: WindowAppearance) -> Self {
        Self {
            displays: fixtures::displays(),
            readings: fixtures::readings(),
            settings: fixtures::settings(),
            appearance,
            has_way_back: true,
        }
    }

    /// The MacBook shows the image of the main display. The names are long.
    fn mirrored(appearance: WindowAppearance) -> Self {
        let mut scene = Self::new(appearance);
        let mut layout = Layout::of(&scene.displays);
        let (built_in, left) = (
            fixtures::key(fixtures::BUILT_IN),
            fixtures::key(fixtures::LEFT),
        );
        layout.set_mirror(&built_in, Some(&left));
        for (display, placement) in scene.displays.iter_mut().zip(layout.placements) {
            display.placement = placement;
            display.name = format!("{} with a very long name of its model", display.name);
        }
        scene.settings.desks[1].name = "A desk with a name that is longer than its row".to_owned();
        scene
    }

    /// Opens a window, performs the steps, and returns the image.
    fn picture<V: Render + 'static>(
        &self,
        size: Size<Pixels>,
        steps: &[Step],
        build: &impl Fn(&mut Window, &mut gpui_kit::Context<V>) -> V,
    ) -> Result<RgbaImage> {
        let mut cx = app(self)?;
        let window = cx.open_window(size, |window, cx| {
            let view = cx.new(|cx| build(window, cx));
            // Nothing is behind the panel, so the picture has an opaque background.
            let background = cx.theme().background;
            cx.new(|cx| Root::new(view, window, cx).bg(background))
        })?;
        cx.run_until_parked();
        // GPUI announces the appearance of a new window, which replaces the colors.
        cx.update(|cx| theme::apply(self.appearance, cx));
        let draw = |cx: &mut HeadlessAppContext| {
            let result = cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
            result
        };
        for step in steps {
            draw(&mut cx)?;
            cx.update_window(window.into(), |_, window, cx| perform(*step, window, cx))??;
            cx.run_until_parked();
        }
        cx.advance_clock(ANSWER_TIME);
        draw(&mut cx)?;
        draw(&mut cx)?;
        cx.capture_screenshot(window.into())
    }

    fn single(appearance: WindowAppearance) -> Self {
        Self {
            displays: vec![fixtures::built_in()],
            settings: Settings::default(),
            ..Self::new(appearance)
        }
    }
}

fn main() -> Result<()> {
    let mut arguments = std::env::args().skip(1);
    let directory = arguments
        .next()
        .context("Pass the directory for the images")?;
    let output = Output {
        directory: Path::new(&directory),
    };
    let is_complete = arguments.any(|argument| argument == "--all");
    for (suffix, appearance) in [
        ("dark", WindowAppearance::Dark),
        ("light", WindowAppearance::Light),
    ] {
        let name = |name: &str| format!("{name}-{suffix}");
        output.panel(&name("panel"), Scene::new(appearance), vec![])?;
        output.panel(
            &name("preview"),
            Scene::new(appearance),
            vec![Step::Move(at(86., 270.), false)],
        )?;
        output.panel(
            &name("arrange"),
            Scene::new(appearance),
            vec![
                Step::Press(at(330., 90.)),
                Step::Move(at(250., 100.), true),
                Step::Move(at(100., 138.), true),
            ],
        )?;
        output.confirmation(&name("confirmation"), Scene::new(appearance))?;
        for (tab, file) in [
            (Tab::General, "settings-general"),
            (Tab::Shortcuts, "settings-shortcuts"),
            (Tab::Desks, "settings-desks"),
        ] {
            output.preferences(&name(file), Scene::new(appearance), tab)?;
        }
        output.window(
            &name("identify"),
            Scene::new(appearance),
            identify::SIZE,
            vec![],
            |_, cx| {
                OnDesktop(cx.new(|_| Sign {
                    number: 1,
                    name: "Aoba 27U (left)".into(),
                    size: "1920 × 1080".into(),
                }))
            },
        )?;
        if is_complete {
            let mut keys = vec![Step::Key("tab"); 3];
            output.panel(&name("focus"), Scene::new(appearance), keys.clone())?;
            keys.extend([Step::Key("alt-left"); 31]);
            output.panel(&name("keyboard"), Scene::new(appearance), keys)?;
            output.panel(&name("single"), Scene::single(appearance), vec![])?;
            output.panel(
                &name("mirror"),
                Scene::mirrored(appearance),
                click(at(171., 104.)),
            )?;
            output.panel(
                &name("dimmed"),
                Scene::new(appearance),
                click(at(220., 90.)),
            )?;
            output.panel(
                &name("save-desk"),
                Scene::new(appearance),
                click(at(300., 531.)),
            )?;
            let mut scene = Scene::new(appearance);
            scene.displays[0].physical_size = None;
            output.panel(&name("no-size"), scene, click(at(320., 335.)))?;
            let mut scene = Scene::new(appearance);
            for id in 3..12 {
                let mut desk = scene.settings.desks[1].clone();
                (desk.id, desk.name) = (id, format!("Desk {id}"));
                scene.settings.desks.push(desk);
            }
            output.panel(&name("many-desks"), scene, vec![])?;
            let mut scene = Scene::new(appearance);
            scene.settings = Settings::default();
            output.preferences(&name("settings-empty"), scene, Tab::Desks)?;
            output.panel(
                &name("sizes"),
                Scene::new(appearance),
                click(at(230., 238.)),
            )?;
            let mut scene = Scene::new(appearance);
            scene.has_way_back = false;
            output.confirmation(&name("confirmation-rejected"), scene)?;
            output.panel(&name("trial"), Scene::new(appearance), click(at(86., 270.)))?;
        }
    }
    Ok(())
}

struct Output<'a> {
    directory: &'a Path,
}

impl Output<'_> {
    fn panel(&self, name: &str, scene: Scene, steps: Vec<Step>) -> Result<()> {
        self.window(name, scene, panel::SIZE, steps, Panel::new)
    }

    fn preferences(&self, name: &str, scene: Scene, tab: Tab) -> Result<()> {
        self.window(name, scene, preferences::SIZE, vec![], move |window, cx| {
            let mut preferences = Preferences::new(window, cx);
            preferences.show_tab(tab, cx);
            preferences
        })
    }

    fn confirmation(&self, name: &str, scene: Scene) -> Result<()> {
        let has_way_back = scene.has_way_back;
        self.window(
            name,
            scene,
            confirmation::SIZE,
            vec![],
            move |window, cx| {
                Desktop::shared(cx).update(cx, |desktop, cx| {
                    desktop.set_main(&fixtures::key(fixtures::RIGHT), cx);
                    if !has_way_back {
                        desktop.revert(cx);
                    }
                });
                Confirmation::new(window, cx)
            },
        )
    }

    /// Opens a window, performs the steps, and writes the image.
    fn window<V: Render + 'static>(
        &self,
        name: &str,
        scene: Scene,
        size: Size<Pixels>,
        steps: Vec<Step>,
        build: impl Fn(&mut Window, &mut gpui_kit::Context<V>) -> V,
    ) -> Result<()> {
        // The panel gets the height of its content, but its content fills only the
        // size that the window has when it opens. The first picture contains the
        // height, and the second one the complete content.
        let mut picture = scene.picture(size, &steps, &build)?;
        let content = Size {
            width: px(picture.width() as f32 / SCALE),
            height: px(picture.height() as f32 / SCALE),
        };
        if content != size {
            picture = scene.picture(content, &steps, &build)?;
        }
        self.save(picture, name)
            .with_context(|| format!("Failed to write {name}"))
    }

    fn save(&self, picture: RgbaImage, name: &str) -> Result<()> {
        let path = self.directory.join(format!("{name}.png"));
        // The windows are opaque, so the image needs no transparency.
        let image = DynamicImage::from(picture).into_rgb8();
        let file = BufWriter::new(File::create(&path)?);
        image.write_with_encoder(PngEncoder::new_with_quality(
            file,
            CompressionType::Best,
            FilterType::Adaptive,
        ))?;
        println!("{}", path.display());
        Ok(())
    }
}

/// A sign on a plain desktop.
struct OnDesktop(Entity<Sign>);

impl Render for OnDesktop {
    fn render(&mut self, _: &mut Window, cx: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.0.clone())
    }
}

/// Creates an app without a display.
fn app(scene: &Scene) -> Result<HeadlessAppContext> {
    let text_system = gpui_kit::platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_kit::platform::current_headless_renderer()
    });
    let sender = cx.update(|cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        theme::apply(scene.appearance, cx);
        cx.set_reduce_motion(true);
        cx.set_global(scene.settings.clone());
        actions::init(cx);
        text_input::init(cx);
        let mac = FakeMac::new(scene.displays.clone());
        if !scene.has_way_back {
            let mut state = mac.state.borrow_mut();
            state.rejected = Some(Layout::of(&scene.displays));
            state.can_restore = false;
        }
        mac.desktop(cx).1
    });
    sender.unbounded_send(scene.readings.clone())?;
    cx.run_until_parked();
    Ok(cx)
}

fn perform(step: Step, window: &mut Window, cx: &mut App) -> Result<()> {
    let modifiers = Modifiers::default();
    let event = match step {
        Step::Press(position) => PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        Step::Move(position, is_pressed) => PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: is_pressed.then_some(MouseButton::Left),
            modifiers,
        }),
        Step::Release(position) => PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
        }),
        Step::Key(key) => PlatformInput::KeyDown(KeyDownEvent {
            keystroke: Keystroke::parse(key)?,
            is_held: false,
            prefer_character_input: false,
        }),
    };
    window.dispatch_event(event, cx);
    Ok(())
}
