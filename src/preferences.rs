//! Settings view: the settings of the shell and of evaluation as editable
//! rows, sorted into pages.
//!
//! A list on the left selects the page and holds the button that saves. The
//! page itself is one column of a bounded width, so a row stays readable on
//! a wide window. Its sections are plain surfaces with a heading, without a
//! frame and without folding; every row of a page shares one label column.
//! A new subject becomes a page and a new group a section.
//!
//! The view edits `ShellSettings` in place. The application reads the theme,
//! the scale, the frame limit and the presentation mode from that structure on
//! every frame, so an edit shows on the next one; nothing here applies a value
//! itself. Writing the file is a separate, explicit step reported back to the
//! caller.
//!
//! The slider ranges are narrower than the ranges the settings file accepts.
//! A value outside a slider range that was written into the file by hand is
//! pulled into the range when its page is first shown.

use crate::config::ini::Ini;
use crate::config::settings::{AnimCurve, PresentModeCfg, TabStyle};
use crate::config::{SettingsFile, ShellSettings};
use crate::core::Result;
use crate::font::FontId;
use crate::gui::layout::Style;
use crate::gui::{Frame, TextAlign};
use crate::plot::PALETTE;
use crate::render::Color;

/// Section of the settings file that holds the values owned by this view.
const SECTION: &str = "interface";

/// Section that holds the settings of evaluation.
const COMPUTE: &str = "compute";

/// Bounds of the time the views evaluate for in one frame, in milliseconds.
const SLICE_RANGE: (u32, u32) = (1, 50);

/// Most threads evaluation can be set to.
const MAX_THREADS: u32 = 32;

/// Captions of the pages, in the order of the list.
const PAGES: [&str; 3] = ["Interface", "Display", "Computation"];

/// Width of the page list, the bounds of the width of a page and the clear
/// space around a page, in logical units.
const NAV_WIDTH: f32 = 180.0;
const PAGE_WIDTH: (f32, f32) = (360.0, 660.0);
const PAGE_PAD: f32 = 24.0;

/// Inner padding of a section and the distance between two sections, in
/// logical units.
const SECTION_PAD: f32 = 14.0;
const SECTION_GAP: f32 = 12.0;

pub struct Preferences {
    /// Whether the application shows its diagnostic block.
    pub diagnostics: bool,
    /// Whether the application shows the frame rate in the bottom right corner.
    pub fps_counter: bool,
    /// Milliseconds of every frame the graph traces for and the scene waits
    /// for the rows its threads evaluate.
    pub slice_ms: u32,
    /// Threads evaluation is set to; nought uses every core.
    threads: u32,
    /// Cores the system reports, asked once.
    cores: usize,
    /// Index into `PAGES` of the page on screen.
    page: usize,
    /// Accent colour as typed. Kept apart from the stored colour so a half
    /// typed value stays on screen without being applied.
    accent_text: String,
    /// Outcome of the last save, shown under the page title until a setting
    /// changes again.
    status: String,
}

impl Preferences {
    pub fn new(settings: &SettingsFile) -> Preferences {
        let ini = settings.document();
        Preferences {
            diagnostics: ini.get_bool(SECTION, "diagnostics", false),
            fps_counter: ini.get_bool(SECTION, "fps_counter", true),
            slice_ms: ini.get_u32_clamped(COMPUTE, "frame_ms", 6, SLICE_RANGE.0, SLICE_RANGE.1),
            threads: ini.get_u32_clamped(COMPUTE, "threads", 0, 0, MAX_THREADS),
            cores: std::thread::available_parallelism().map_or(1, |count| count.get()),
            page: ini.get_usize(SECTION, "settings_page", 0).min(PAGES.len() - 1),
            accent_text: format!("#{:06X}", settings.shell.accent_rgb),
            status: String::new(),
        }
    }

    pub fn store(&self, ini: &mut Ini) {
        ini.set_bool(SECTION, "diagnostics", self.diagnostics);
        ini.set_bool(SECTION, "fps_counter", self.fps_counter);
        ini.set_usize(SECTION, "settings_page", self.page);
        ini.set_u32(COMPUTE, "frame_ms", self.slice_ms);
        ini.set_u32(COMPUTE, "threads", self.threads);
    }

    /// Threads the graph and the scene evaluate on.
    pub fn threads(&self) -> usize {
        if self.threads == 0 { self.cores } else { self.threads as usize }
    }

    /// Records the outcome of a save the caller performed.
    pub fn report_save(&mut self, result: Result<()>) {
        self.status = match result {
            Ok(()) => "Settings saved.".to_string(),
            Err(error) => error.to_string(),
        };
    }

    /// Declares the view, filling the container it is called in.
    ///
    /// `active_mode` names the presentation mode the swapchain currently runs,
    /// which differs from the requested one when the surface does not offer
    /// it. Returns true when the operator asked for the settings to be saved.
    pub fn build(&mut self, frame: &mut Frame<'_>, shell: &mut ShellSettings, active_mode: &str) -> bool {
        let margin = frame.ui.m(frame.ui.theme.panel_margin);
        let gap = frame.ui.m(frame.ui.theme.gap);
        let row = frame.ui.m(frame.ui.theme.row_height);
        let (panel, text) = (frame.ui.theme.panel, frame.ui.theme.text);

        // The page takes what the list, the clear space around it and the
        // scroll indicator leave, inside its bounds. Rows are about as wide
        // as a section, which bounds their label column.
        let reserved = frame.ui.theme.scrollbar + frame.ui.theme.scrollbar_gap;
        let logical = frame.ui.viewport().w / frame.ui.scale().max(0.1);
        let width = (logical - NAV_WIDTH - PAGE_PAD * 2.0 - reserved).clamp(PAGE_WIDTH.0, PAGE_WIDTH.1);
        frame.ui.set_panel_width(width);

        frame.begin(Style::row().grow(1.0).shrink(1.0));

        let list = Style::column().width_px(frame.ui.m(NAV_WIDTH)).padding(margin).gap(gap);
        frame.begin_frame(list, panel, Color::TRANSPARENT);
        self.page = self.page.min(PAGES.len() - 1);
        frame.nav("settings.page", &mut self.page, &PAGES);
        frame.spacer(1.0);
        let save = frame.button_styled("Save settings", Style::row().height_px(row));
        frame.end();

        let mut changed = false;
        let pad = frame.ui.m(PAGE_PAD);
        frame.begin_scroll("settings", Style::column().grow(1.0).shrink(1.0).padding(pad));
        let page = Style::column().width_px(frame.ui.m(width)).gap(frame.ui.m(SECTION_GAP));
        frame.begin(page);
        let title = (frame.ui.font_px() * 1.6).round();
        frame.label_sized(PAGES[self.page], text, FontId::Ui, title, TextAlign::Left, Style::row());
        if !self.status.is_empty() {
            frame.hint(&self.status);
        }
        match self.page {
            0 => {
                changed |= self.look(frame, shell);
                changed |= motion(frame, shell);
                changed |= input(frame, shell);
            }
            1 => {
                changed |= self.frames(frame, shell);
                changed |= presentation(frame, shell, active_mode);
            }
            _ => changed |= self.computation(frame),
        }
        frame.end();
        frame.end_scroll();
        frame.end();

        // A statement about the file stops being true once a value differs
        // from what was written.
        if changed {
            self.status.clear();
        }
        save
    }

    /// Scale, font, accent and metrics of the interface.
    fn look(&mut self, frame: &mut Frame<'_>, shell: &mut ShellSettings) -> bool {
        let mut changed = false;
        begin_section(frame, "Appearance");
        changed |= frame.slider("UI scale", &mut shell.ui_scale, 0.75, 2.0, 2, "x");
        changed |= frame.slider("Font size", &mut shell.ui_font_px, 10.0, 18.0, 0, "px");

        // Applied on every edit that leaves a complete colour in the field;
        // anything else waits for more typing.
        if frame.text_edit("Accent RGB", &mut self.accent_text) {
            if let Some(rgb) = parse_rgb(&self.accent_text) {
                shell.accent_rgb = rgb;
                changed = true;
            }
        }

        // The colours of the plot series double as ready made accents.
        frame.begin_labelled("Accent");
        let mut accent = Color::hex(shell.accent_rgb);
        if frame.swatch("accent.sample", &mut accent, &PALETTE) {
            let [r, g, b, _] = accent.0;
            shell.accent_rgb = (r as u32) << 16 | (g as u32) << 8 | b as u32;
            self.accent_text = format!("#{:06X}", shell.accent_rgb);
            changed = true;
        }
        frame.spacer(1.0);
        frame.end();

        let a = &mut shell.appearance;
        let mut tab_style = a.tab_style as usize;
        if frame.combo("Tab style", &mut tab_style, &["Underline", "Box"]) {
            a.tab_style = if tab_style == 1 { TabStyle::Box } else { TabStyle::Underline };
            changed = true;
        }
        changed |= frame.slider("Row height", &mut a.row_height, 14.0, 48.0, 0, "px");
        changed |= frame.slider("Spacing", &mut a.gap, 0.0, 16.0, 0, "px");
        frame.end();
        changed
    }

    /// Pacing of the frame loop and the two readouts of it.
    fn frames(&mut self, frame: &mut Frame<'_>, shell: &mut ShellSettings) -> bool {
        let mut changed = false;
        begin_section(frame, "Frames");
        changed |= frame.toggle("Unlimited frames", &mut shell.frame_unlimited);
        frame.begin_disabled(shell.frame_unlimited);
        changed |= frame.slider_u32("Frame limit", &mut shell.frame_limit, 0, 240, "fps");
        frame.end_disabled();
        changed |= frame.toggle("FPS counter", &mut self.fps_counter);
        changed |= frame.toggle("Diagnostics", &mut self.diagnostics);
        frame.hint("A frame limit of 0 draws a frame only when input arrives or an animation runs.");
        frame.end();
        changed
    }

    /// Settings of evaluation.
    fn computation(&mut self, frame: &mut Frame<'_>) -> bool {
        let mut changed = false;
        begin_section(frame, "Evaluation");
        changed |= frame.slider_u32("Time per frame", &mut self.slice_ms, SLICE_RANGE.0, SLICE_RANGE.1, "ms");
        frame.hint("A frame waits this long for the pictures of the graph and the rows of the scene, and is drawn without those that are not finished.");
        frame.hint("Everything is evaluated on the threads below; the thread that draws evaluates nothing.");
        frame.hint("A costly picture is finished over several frames; a longer time finishes it sooner and draws fewer frames meanwhile.");
        changed |= frame.slider_u32("Threads", &mut self.threads, 0, MAX_THREADS, "");
        frame.readout("In use", &format!("{} threads, {} cores", self.threads(), self.cores));
        frame.hint("0 uses every core. The pictures are the same whatever the number of threads.");
        frame.end();
        changed
    }
}

/// Opens a section of a page: a surface without a frame that stacks its
/// rows under a heading. `Frame::end` closes it.
fn begin_section(frame: &mut Frame<'_>, title: &str) {
    let pad = frame.ui.m(SECTION_PAD);
    let gap = frame.ui.m(frame.ui.theme.gap);
    let (fill, dim) = (frame.ui.theme.panel, frame.ui.theme.text_dim);
    frame.begin_frame(Style::column().padding(pad).gap(gap), fill, Color::TRANSPARENT);
    frame.label_styled(title, dim, FontId::Ui, TextAlign::Left, Style::row());
    frame.gap(4.0);
}

/// Transitions of the widgets.
fn motion(frame: &mut Frame<'_>, shell: &mut ShellSettings) -> bool {
    let mut changed = false;
    begin_section(frame, "Animation");
    let a = &mut shell.appearance;
    changed |= frame.toggle("Animations", &mut a.animate);
    frame.begin_disabled(!a.animate);
    changed |= frame.slider("Animation time", &mut a.anim_ms, 10.0, 1_000.0, 0, "ms");
    let mut curve = a.anim_curve as usize;
    if frame.combo("Animation curve", &mut curve, &["Linear", "Ease in", "Ease out", "Ease in-out"]) {
        a.anim_curve = match curve {
            0 => AnimCurve::Linear,
            1 => AnimCurve::EaseIn,
            2 => AnimCurve::EaseOut,
            _ => AnimCurve::EaseInOut,
        };
        changed = true;
    }
    frame.end_disabled();
    frame.end();
    changed
}

/// How the widgets answer the keyboard and the pointer.
fn input(frame: &mut Frame<'_>, shell: &mut ShellSettings) -> bool {
    let mut changed = false;
    begin_section(frame, "Input");
    let a = &mut shell.appearance;
    changed |= frame.toggle("Keyboard traversal", &mut a.keyboard_focus);
    changed |= frame.toggle("Focus outline", &mut a.focus_ring);
    changed |= frame.toggle("Accent hover", &mut a.accent_hover);
    changed |= frame.toggle("Numeric entry", &mut a.numeric_entry);
    frame.end();
    changed
}

/// Presentation mode of the swapchain.
fn presentation(frame: &mut Frame<'_>, shell: &mut ShellSettings, active_mode: &str) -> bool {
    let mut changed = false;
    begin_section(frame, "Presentation");
    let r = &mut shell.render;
    let mut mode = r.present_mode.index();
    if frame.combo("Present mode", &mut mode, &PresentModeCfg::LABELS) {
        r.present_mode = PresentModeCfg::from_index(mode);
        changed = true;
    }
    // An explicit mode does not consult the switch.
    frame.begin_disabled(r.present_mode != PresentModeCfg::Auto);
    changed |= frame.toggle("VSync", &mut r.vsync);
    frame.end_disabled();
    frame.readout("Active mode", active_mode);
    frame.hint("VSync is used by the Auto present mode.");
    frame.end();
    changed
}

/// Reads a colour written as six hexadecimal digits with an optional leading
/// hash. Shorter and longer inputs are refused, so a value is never applied
/// halfway through being typed.
fn parse_rgb(text: &str) -> Option<u32> {
    let digits = text.trim();
    let digits = digits.strip_prefix('#').unwrap_or(digits);
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_need_exactly_six_digits() {
        assert_eq!(parse_rgb("#4A9EFF"), Some(0x4A9EFF));
        assert_eq!(parse_rgb(" e0a040 "), Some(0xE0A040));
        assert_eq!(parse_rgb("#4A9EF"), None);
        assert_eq!(parse_rgb("#4A9EFF0"), None);
        assert_eq!(parse_rgb("#4A9EFG"), None);
        assert_eq!(parse_rgb("+4A9EF"), None);
    }
}