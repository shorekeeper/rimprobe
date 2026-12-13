//! Application lifetime and frame assembly.
//!
//! Settings are loaded before the window, the Vulkan instance and the font
//! atlas exist, so resource construction observes them from the first
//! allocation.
//!
//! One loop iteration is one frame: native messages are folded into the input
//! snapshot, the widget tree is declared and solved, and both draw lists are
//! submitted. Window commands are applied after submission, because the system
//! move loop is modal and consumes the release of the press that started it;
//! the interface gives up the pointer before the move begins.
//!
//! Interface settings are live: the theme, the scale, the frame limit and the
//! presentation mode are read from the settings on every frame, so an edit on
//! the settings view shows on the next one. Window geometry, the notation of
//! the workspace and the interface settings are written back on a clean
//! shutdown, and earlier when the operator asks for it.
//!
//! The loop is paced in one of three ways. Without a limit, presentation
//! alone holds it back. With a limit, the remainder of the frame interval is
//! slept. With a limit of nought a frame is drawn on demand: after input, a
//! few frames are drawn so state that lags a frame behind can settle, and
//! then the thread waits for the next message or for the moment the interface
//! asks for, such as the next blink of a caret. While an animation runs, of
//! a widget or of a value the application advances, frames follow each other
//! at a bounded rate instead.

use std::time::{Duration, Instant};

use crate::config::{SettingsFile, ShellSettings};
use crate::core::Result;
use crate::font::{FontId, FontSystem};
use crate::gui::layout::{Align, Edges, Style};
use crate::gui::theme::Theme;
use crate::gui::{Frame, TextAlign, Ui, WindowButton};
use crate::platform::{Event, Window};
use crate::preferences::Preferences;
use crate::render::{Color, DrawList, Rect, Renderer};
use crate::workspace::Workspace;

/// Window title and the name reported to the Vulkan driver.
const APP_NAME: &str = "Rimprobe";

/// Settings file, resolved against the working directory.
const SETTINGS_PATH: &str = "rimprobe.ini";

/// Pause after a frame that presented nothing. A minimized window has no
/// swapchain to block on, and without the pause the loop would spin a core.
const IDLE_SLEEP: Duration = Duration::from_millis(8);

/// Frames drawn after the last input before an on demand loop may rest. Hit
/// testing, column widths and scroll requests all read the geometry of the
/// previous frame, so the frame that receives an event is not yet the picture
/// that event leads to.
const SETTLE_FRAMES: u32 = 3;

/// Smallest client size of the window in logical units.
const MIN_WINDOW: (u32, u32) = (640, 480);

/// Shortest time between two frames of an on demand loop while an animation
/// runs: 120 frames a second. Where presentation blocks for longer it paces
/// the loop; where it does not block, this does.
const ANIMATION_INTERVAL: Duration = Duration::from_micros(8_333);

/// Shortest span the frame rate is averaged over, in seconds.
const METER_SPAN: f32 = 0.5;

/// Presented frames per second. The value is renewed once a span has passed,
/// so it reads steadily; in an on demand loop the span includes the rest
/// before a frame, and the rate is correspondingly low.
struct FrameMeter {
    since: Instant,
    frames: u32,
    fps: f32,
}

impl FrameMeter {
    fn new(now: Instant) -> FrameMeter {
        FrameMeter { since: now, frames: 0, fps: 0.0 }
    }

    /// Counts one presented frame.
    fn count(&mut self, now: Instant) {
        self.frames += 1;
        let span = now.duration_since(self.since).as_secs_f32();
        if span >= METER_SPAN {
            self.fps = self.frames as f32 / span;
            (self.since, self.frames) = (now, 0);
        }
    }
}

/// Window commands collected while the frame is declared.
#[derive(Debug, Clone, Copy, Default)]
struct WindowActions {
    drag: bool,
    toggle_maximized: bool,
    minimize: bool,
    close: bool,
}

pub fn run() -> Result<()> {
    let mut settings = SettingsFile::load(SETTINGS_PATH)?;
    let initial = settings.shell.clone();

    let mut window = Window::new(APP_NAME, initial.window.width, initial.window.height)?;
    window.set_min_size(MIN_WINDOW.0, MIN_WINDOW.1);
    if initial.window.maximized {
        window.toggle_maximized();
    }

    // Declaration order is destruction order reversed: the font system holds
    // only a texture identifier and goes first, the renderer follows and the
    // window outlives the surface created on it.
    let mut renderer = Renderer::new(APP_NAME, &window, &initial.render)?;
    let mut fonts = FontSystem::new(
        &initial.font.ui_path,
        &initial.font.mono_path,
        initial.font.atlas_size,
        initial.font.gamma,
        &mut renderer,
    )?;

    // The appearance section is pushed into the theme at the start of every
    // frame, so only the fixed palette is chosen here.
    let mut ui = Ui::new(Theme::dark(Color::hex(initial.accent_rgb)));
    ui.attach_clipboard(window.clipboard());
    let mut workspace = Workspace::new(settings.document());
    let mut preferences = Preferences::new(&settings);
    let mut base = DrawList::new();
    let mut top = DrawList::new();
    let mut events: Vec<Event> = Vec::with_capacity(64);
    let started = Instant::now();
    // Start of the previous frame and the smoothed frame time in milliseconds,
    // for the diagnostic block.
    let (mut previous, mut frame_ms) = (started, 0.0f32);
    // Frames still owed to the last input, and the frame rate shown on screen.
    let mut settle = SETTLE_FRAMES;
    let mut meter = FrameMeter::new(started);

    // Both are set by the build script from version.json.
    crate::log_info!("app", "{} {} ({})", APP_NAME, env!("RIMPROBE_VERSION"), env!("RIMPROBE_LABEL"));
    crate::log_info!("app", "renderer ready on {}", renderer.device_name());
    crate::log_info!("app", "interface font {}", fonts.family_name());
    crate::log_info!("app", "settings {}", settings.path().display());

    while window.poll_events(&mut events) {
        let frame_started = Instant::now();
        let sample_ms = frame_started.duration_since(previous).as_secs_f32() * 1_000.0;
        previous = frame_started;
        frame_ms = if frame_ms <= 0.0 { sample_ms } else { frame_ms + (sample_ms - frame_ms) * 0.08 };
        let dropped = window.take_dropped();
        if !events.is_empty() || !dropped.is_empty() {
            settle = SETTLE_FRAMES;
        }
        for event in events.drain(..) {
            ui.on_event(&event);
        }
        for path in dropped {
            workspace.import_file(&path);
        }

        let (width, height) = window.client_size();
        renderer.resize(width, height);

        // The interface scale is the operator factor times the monitor factor,
        // and the font size follows it so text and metrics stay in proportion.
        let viewport = Rect::new(0.0, 0.0, width as f32, height as f32);
        let shell = &mut settings.shell;
        ui.theme.apply(Color::hex(shell.accent_rgb), &shell.appearance);
        let scale = shell.ui_scale * window.dpi_scale();
        let font_px = (shell.ui_font_px * scale).round();
        let time = frame_started.duration_since(started).as_secs_f32();
        ui.starts_frame(viewport, scale, font_px, font_px, time);
        workspace.set_compute(Duration::from_millis(preferences.slice_ms as u64), preferences.threads());

        let (actions, save) = {
            let mut frame = Frame::new(&mut ui, &mut fonts);
            let maximized = window.is_maximized();
            build(&mut frame, &mut workspace, &mut preferences, shell, &renderer, maximized)
        };
        if preferences.diagnostics {
            ui.set_overlay(diagnostics(&renderer, &fonts, frame_ms, (width, height)));
        }
        ui.ends_frame();
        workspace.prepare(&ui, &mut renderer);

        // Both calls do nothing unless the value changed; a change rebuilds
        // the swapchain at the start of the next presented frame.
        renderer.set_vsync(settings.shell.render.vsync);
        renderer.set_present_mode(settings.shell.render.present_mode);
        if save {
            workspace.store(settings.document_mut());
            preferences.store(settings.document_mut());
            preferences.report_save(settings.save());
        }

        base.begin(width as f32, height as f32, renderer.white_texture());
        ui.draw_tree(&mut fonts, &mut base);
        workspace.draw(&ui, &mut fonts, &mut base);
        base.end();

        // With the system frame removed, the edge drawn here is the only
        // persistent statement of which window is active.
        top.begin(width as f32, height as f32, renderer.white_texture());
        ui.draw_top(&mut fonts, &mut top);
        let edge = if ui.window_focused() { ui.theme.accent } else { ui.theme.border_strong };
        if preferences.fps_counter {
            draw_fps(&ui, &mut fonts, &mut top, viewport, meter.fps);
        }
        top.stroke_rect(viewport, ui.line(1.0), edge);
        top.end();

        fonts.flush(&mut renderer)?;
        let presented = renderer.render(&base, &top, workspace.layer())?;
        window.set_cursor(ui.cursor());

        if actions.close {
            window.close();
        } else {
            if actions.toggle_maximized {
                window.toggle_maximized();
            }
            if actions.minimize {
                window.minimize();
            }
            if actions.drag {
                ui.release_pointer();
                window.begin_drag();
            }
        }

        if presented {
            meter.count(Instant::now());
        }
        settle = settle.saturating_sub(1);

        let pacing = &settings.shell;
        let minimized = width == 0 || height == 0;
        if !presented && !minimized {
            // The swapchain went out of date; the next frame rebuilds it.
            std::thread::sleep(IDLE_SLEEP);
        } else if !pacing.frame_unlimited && pacing.frame_limit == 0 {
            // On demand. A minimized window shows nothing and waits for the
            // message that restores it.
            if minimized {
                window.wait_events(None);
            } else if settle == 0 {
                match ui.frame_due_in() {
                    // An animation wants every frame. The rest of the
                    // interval is slept, as a limited loop does, so a
                    // presentation mode that does not block cannot spin.
                    Some(seconds) if seconds <= 0.0 => {
                        let elapsed = frame_started.elapsed();
                        if elapsed < ANIMATION_INTERVAL {
                            std::thread::sleep(ANIMATION_INTERVAL - elapsed);
                        }
                    }
                    Some(seconds) => {
                        let wait = Duration::from_secs_f32(seconds).saturating_sub(frame_started.elapsed());
                        // One millisecond over, so a wait that is rounded down
                        // does not end just short of the moment it aims at.
                        if !wait.is_zero() {
                            window.wait_events(Some(wait + Duration::from_millis(1)));
                        }
                    }
                    None => window.wait_events(None),
                }
            }
        } else if minimized {
            std::thread::sleep(IDLE_SLEEP);
        } else if !pacing.frame_unlimited {
            let target = Duration::from_secs_f32(1.0 / pacing.frame_limit as f32);
            let elapsed = frame_started.elapsed();
            if elapsed < target {
                std::thread::sleep(target - elapsed);
            }
        }
    }

    // Views own device objects the renderer never held; they go first.
    workspace.destroy(&renderer);

    let normal = window.normal_size();
    settings.shell.window.width = normal.0.max(640);
    settings.shell.window.height = normal.1.max(480);
    settings.shell.window.maximized = window.is_maximized();
    workspace.store(settings.document_mut());
    preferences.store(settings.document_mut());
    settings.save()
}

/// Draws the frame rate on a plate in the bottom right corner of the window.
/// The plate is sized for four digits, so it does not change width with the
/// number it shows.
fn draw_fps(ui: &Ui, fonts: &mut FontSystem, list: &mut DrawList, viewport: Rect, fps: f32) {
    let px = ui.font_px();
    let pad = ui.m(ui.theme.padding);
    let text = format!("{:.0} fps", fps.min(9999.0));
    let room = fonts.measure("9999 fps", FontId::Mono, px);
    let height = fonts.line_height(FontId::Mono, px);

    let plate = Rect::new(
        (viewport.right() - room - pad * 3.0).round(),
        (viewport.bottom() - height - pad * 2.0).round(),
        (room + pad * 2.0).round(),
        (height + pad).round(),
    );
    list.fill_rect(plate, ui.theme.surface_dark.with_alpha(0.85));
    let baseline = fonts.baseline_centered(FontId::Mono, px, plate.y, plate.h);
    let width = fonts.measure(&text, FontId::Mono, px);
    let x = (plate.right() - pad - width).round();
    fonts.draw_text(list, x, baseline, &text, FontId::Mono, px, ui.theme.text_dim);
}

/// Lines of the diagnostic block. Counters describe the previous submitted
/// frame, because the current one has not been recorded yet.
fn diagnostics(renderer: &Renderer, fonts: &FontSystem, frame_ms: f32, surface: (u32, u32)) -> Vec<String> {
    let stats = renderer.stats();
    let fps = if frame_ms > 0.0 { 1_000.0 / frame_ms } else { 0.0 };
    vec![
        format!("device   {}", renderer.device_name()),
        format!("frame    {:6.2} ms  {:6.1} fps", frame_ms, fps),
        format!("surface  {} x {}", surface.0, surface.1),
        format!("present  {}", renderer.active_present_mode()),
        format!("draw     {} calls  {} vertices", stats.draw_calls, stats.vertices),
        format!("upload   {} copies  {} bytes", stats.uploads, stats.upload_bytes),
        format!("glyphs   {} cached  atlas {:.0} %", fonts.cached_glyphs(), fonts.atlas_used() * 100.0),
    ]
}

/// Declares the frame: the caption strip and the selected view below it.
///
/// The window has no system frame, so the strip is what moves it. The title,
/// the view selector and the buttons are ordinary widgets; the caption zone
/// takes whatever width they leave.
///
/// Returns the window commands and whether the operator asked for the
/// settings to be saved.
fn build(
    frame: &mut Frame<'_>,
    workspace: &mut Workspace,
    preferences: &mut Preferences,
    shell: &mut ShellSettings,
    renderer: &Renderer,
    maximized: bool,
) -> (WindowActions, bool) {
    let mut actions = WindowActions::default();
    // The strip carries the view selector, whose entries are one control row
    // high, so it never becomes lower than a row with a little clearance.
    let theme = &frame.ui.theme;
    let strip = frame.ui.m(theme.caption_height.max(theme.row_height + 6.0));
    let pad = frame.ui.m(frame.ui.theme.padding * 2.0);
    let (fill, edge) = (frame.ui.theme.panel_header, frame.ui.theme.border);
    let text = frame.ui.theme.text;

    // Padding on the leading side only, so the close button reaches the corner
    // and a pointer thrown to the top right of the screen lands on it.
    frame.begin_frame(
        Style::row()
            .height_px(strip)
            .padding_edges(Edges { left: pad, ..Edges::default() })
            .gap(pad)
            .align(Align::Center),
        fill,
        edge,
    );
    frame.label_styled(APP_NAME, text, FontId::Ui, TextAlign::Left, Style::row().height_px(strip));
    workspace.view_tabs(frame);

    let caption = frame.caption("window.caption", Style::row().grow(1.0).align_self(Align::Stretch));
    actions.drag = caption.drag;
    actions.toggle_maximized = caption.double;

    if frame.window_button("window.minimize", WindowButton::Minimize) {
        actions.minimize = true;
    }
    let size_button = if maximized { WindowButton::Restore } else { WindowButton::Maximize };
    if frame.window_button("window.maximize", size_button) {
        actions.toggle_maximized = true;
    }
    if frame.window_button("window.close", WindowButton::Close) {
        actions.close = true;
    }
    frame.end();

    let save = if workspace.shows_settings() {
        preferences.build(frame, shell, &renderer.active_present_mode())
    } else {
        workspace.build(frame);
        false
    };

    (actions, save)
}