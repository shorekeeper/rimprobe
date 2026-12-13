//! Shell settings and the retained INI file that carries them.
//!
//! The file is read before the window, the Vulkan instance and the font atlas
//! are created, so construction settings affect those resources on their first
//! allocation instead of being applied afterwards.
//!
//! `ShellSettings` covers the sections every shell application has: window,
//! render, font and appearance. The hosting application keeps its own sections
//! in the same document and reaches them through `SettingsFile::document` and
//! `SettingsFile::document_mut`. Saving updates known keys in place; unknown
//! sections, unknown keys and comments are written back untouched.

use std::path::{Path, PathBuf};

use crate::config::ini::Ini;
use crate::config::settings::{AppearanceSettings, RenderSettings};
use crate::core::Result;

// Section names, shared by the reader and the writer so the two cannot drift.
const WINDOW: &str = "window";
const RENDER: &str = "render";
const FONT: &str = "font";
const APPEARANCE: &str = "appearance";

/// Window state restored before the first frame. Sizes are client pixels of
/// the restored window, not of the maximized one.
#[derive(Debug, Clone)]
pub struct WindowSettings {
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

/// Font discovery, rasterization and atlas construction settings. An empty
/// path selects an installed system face.
#[derive(Debug, Clone)]
pub struct FontSettings {
    pub ui_path: String,
    pub mono_path: String,
    /// Side of the square glyph atlas in texels, fixed for the process.
    pub atlas_size: u32,
    pub gamma: f32,
}

/// Everything the shell reads from the settings file.
#[derive(Debug, Clone)]
pub struct ShellSettings {
    pub window: WindowSettings,
    pub render: RenderSettings,
    pub font: FontSettings,
    pub appearance: AppearanceSettings,
    /// Accent colour as 0xRRGGBB.
    pub accent_rgb: u32,
    /// Frames per second ceiling applied by the frame loop while
    /// `frame_unlimited` is off. Nought draws a frame only when one is needed.
    pub frame_limit: u32,
    /// No ceiling is applied; presentation alone paces the loop.
    pub frame_unlimited: bool,
    /// Operator scale factor, multiplied by the monitor factor.
    pub ui_scale: f32,
    /// Interface font size in logical pixels at ninety six dpi.
    pub ui_font_px: f32,
}

impl Default for ShellSettings {
    fn default() -> ShellSettings {
        ShellSettings {
            window: WindowSettings { width: 1728, height: 1080, maximized: false },
            render: RenderSettings::default(),
            font: FontSettings {
                ui_path: String::new(),
                mono_path: String::new(),
                atlas_size: 1024,
                gamma: 1.25,
            },
            appearance: AppearanceSettings::default(),
            accent_rgb: 0x4A9EFF,
            frame_limit: 60,
            frame_unlimited: true,
            ui_scale: 1.0,
            ui_font_px: 12.0,
        }
    }
}

impl ShellSettings {
    /// Reads the shell sections. A missing, malformed or out of range entry
    /// falls back to its default and is reported by the INI reader.
    pub fn from_ini(ini: &Ini) -> ShellSettings {
        let d = ShellSettings::default();
        let (r, a) = (&d.render, &d.appearance);

        let window = WindowSettings {
            width: ini.get_u32_clamped(WINDOW, "width", d.window.width, 640, 7680),
            height: ini.get_u32_clamped(WINDOW, "height", d.window.height, 480, 4320),
            maximized: ini.get_bool(WINDOW, "maximized", d.window.maximized),
        };

        let render = RenderSettings {
            validation: ini.get_bool(RENDER, "validation", r.validation),
            device_index: ini.get_i32(RENDER, "device_index", r.device_index),
            device_name: ini.get_string(RENDER, "device_name", &r.device_name),
            log_device_info: ini.get_bool(RENDER, "log_device_info", r.log_device_info),
            frames_in_flight: ini
                .get_u32_clamped(RENDER, "frames_in_flight", r.frames_in_flight, 1, 4),
            swapchain_images: ini
                .get_u32_clamped(RENDER, "swapchain_images", r.swapchain_images, 0, 8),
            present_mode: ini.get_enum(RENDER, "present_mode", r.present_mode),
            vsync: ini.get_bool(RENDER, "vsync", r.vsync),
            max_textures: ini.get_u32_clamped(RENDER, "max_textures", r.max_textures, 4, 4096),
            vertex_buffer_kb: ini
                .get_u32_clamped(RENDER, "vertex_buffer_kb", r.vertex_buffer_kb, 64, 65_536),
            index_buffer_kb: ini
                .get_u32_clamped(RENDER, "index_buffer_kb", r.index_buffer_kb, 64, 65_536),
            background_rgb: read_rgb(ini, RENDER, "background", r.background_rgb),
            float64: ini.get_bool(RENDER, "shader_float64", r.float64),
        };

        let font = FontSettings {
            ui_path: ini.get_string(FONT, "ui_path", &d.font.ui_path),
            mono_path: ini.get_string(FONT, "mono_path", &d.font.mono_path),
            atlas_size: ini.get_u32_clamped(FONT, "atlas_size", d.font.atlas_size, 256, 4096),
            gamma: ini.get_f32_clamped(FONT, "gamma", d.font.gamma, 0.5, 3.0),
        };

        let unit = |key: &str, default: f32| ini.get_f32_clamped(APPEARANCE, key, default, 0.0, 1.0);
        let flag = |key: &str, default: bool| ini.get_bool(APPEARANCE, key, default);
        let metric = |key: &str, default: f32, lo: f32, hi: f32| {
            ini.get_f32_clamped(APPEARANCE, key, default, lo, hi)
        };

        let appearance = AppearanceSettings {
            data_background_rgb: read_rgb(ini, APPEARANCE, "data_background", a.data_background_rgb),
            grid_minor_alpha: unit("grid_minor_alpha", a.grid_minor_alpha),
            separator_alpha: unit("separator_alpha", a.separator_alpha),
            row_height: metric("row_height", a.row_height, 14.0, 64.0),
            gap: metric("gap", a.gap, 0.0, 32.0),
            panel_margin: metric("panel_margin", a.panel_margin, 0.0, 64.0),
            group_padding: metric("group_padding", a.group_padding, 0.0, 64.0),
            caption_height: metric("caption_height", a.caption_height, 18.0, 80.0),
            hint_scale: metric("hint_scale", a.hint_scale, 0.5, 1.5),
            focus_ring: flag("focus_ring", a.focus_ring),
            accent_hover: flag("accent_hover", a.accent_hover),
            group_tick: flag("group_tick", a.group_tick),
            tab_style: ini.get_enum(APPEARANCE, "tab_style", a.tab_style),
            value_column: flag("value_column", a.value_column),
            numeric_entry: flag("numeric_entry", a.numeric_entry),
            popup_shade: unit("popup_shade", a.popup_shade),
            group_activity: flag("group_activity", a.group_activity),
            keyboard_focus: flag("keyboard_focus", a.keyboard_focus),
            splitter_grip: flag("splitter_grip", a.splitter_grip),
            animate: flag("animate", a.animate),
            anim_ms: metric("animation_ms", a.anim_ms, 1.0, 5_000.0),
            anim_curve: ini.get_enum(APPEARANCE, "animation_curve", a.anim_curve),
        };

        // A file that states a limit without the switch is read with nought
        // meaning no limit, which is what such a file says.
        let frame_limit = ini.get_u32_clamped(RENDER, "frame_limit", d.frame_limit, 0, 1_000);
        let unlimited = match ini.raw(RENDER, "frame_limit") {
            Some(_) => frame_limit == 0,
            None => d.frame_unlimited,
        };

        ShellSettings {
            window,
            render,
            font,
            appearance,
            accent_rgb: read_rgb(ini, APPEARANCE, "accent", d.accent_rgb),
            frame_limit,
            frame_unlimited: ini.get_bool(RENDER, "frame_unlimited", unlimited),
            ui_scale: metric("ui_scale", d.ui_scale, 0.5, 4.0),
            ui_font_px: metric("font_size_px", d.ui_font_px, 6.0, 48.0),
        }
    }

    /// Writes the shell sections into a document, leaving every other entry
    /// as it stands.
    pub fn write_to(&self, ini: &mut Ini) {
        ini.set_u32(WINDOW, "width", self.window.width);
        ini.set_u32(WINDOW, "height", self.window.height);
        ini.set_bool(WINDOW, "maximized", self.window.maximized);

        let r = &self.render;
        ini.set_bool(RENDER, "validation", r.validation);
        ini.set_i32(RENDER, "device_index", r.device_index);
        ini.set_string(RENDER, "device_name", &r.device_name);
        ini.set_bool(RENDER, "log_device_info", r.log_device_info);
        ini.set_u32(RENDER, "frames_in_flight", r.frames_in_flight);
        ini.set_u32(RENDER, "swapchain_images", r.swapchain_images);
        ini.set_enum(RENDER, "present_mode", r.present_mode);
        ini.set_bool(RENDER, "vsync", r.vsync);
        ini.set_u32(RENDER, "frame_limit", self.frame_limit);
        ini.set_bool(RENDER, "frame_unlimited", self.frame_unlimited);
        ini.set_u32(RENDER, "max_textures", r.max_textures);
        ini.set_u32(RENDER, "vertex_buffer_kb", r.vertex_buffer_kb);
        ini.set_u32(RENDER, "index_buffer_kb", r.index_buffer_kb);
        write_rgb(ini, RENDER, "background", r.background_rgb);
        ini.set_bool(RENDER, "shader_float64", r.float64);

        ini.set_string(FONT, "ui_path", &self.font.ui_path);
        ini.set_string(FONT, "mono_path", &self.font.mono_path);
        ini.set_u32(FONT, "atlas_size", self.font.atlas_size);
        ini.set_f32(FONT, "gamma", self.font.gamma);

        let a = &self.appearance;
        write_rgb(ini, APPEARANCE, "accent", self.accent_rgb);
        write_rgb(ini, APPEARANCE, "data_background", a.data_background_rgb);
        ini.set_f32(APPEARANCE, "ui_scale", self.ui_scale);
        ini.set_f32(APPEARANCE, "font_size_px", self.ui_font_px);
        ini.set_f32(APPEARANCE, "grid_minor_alpha", a.grid_minor_alpha);
        ini.set_f32(APPEARANCE, "separator_alpha", a.separator_alpha);
        ini.set_f32(APPEARANCE, "row_height", a.row_height);
        ini.set_f32(APPEARANCE, "gap", a.gap);
        ini.set_f32(APPEARANCE, "panel_margin", a.panel_margin);
        ini.set_f32(APPEARANCE, "group_padding", a.group_padding);
        ini.set_f32(APPEARANCE, "caption_height", a.caption_height);
        ini.set_f32(APPEARANCE, "hint_scale", a.hint_scale);
        ini.set_bool(APPEARANCE, "focus_ring", a.focus_ring);
        ini.set_bool(APPEARANCE, "accent_hover", a.accent_hover);
        ini.set_bool(APPEARANCE, "group_tick", a.group_tick);
        ini.set_enum(APPEARANCE, "tab_style", a.tab_style);
        ini.set_bool(APPEARANCE, "value_column", a.value_column);
        ini.set_bool(APPEARANCE, "numeric_entry", a.numeric_entry);
        ini.set_f32(APPEARANCE, "popup_shade", a.popup_shade);
        ini.set_bool(APPEARANCE, "group_activity", a.group_activity);
        ini.set_bool(APPEARANCE, "keyboard_focus", a.keyboard_focus);
        ini.set_bool(APPEARANCE, "splitter_grip", a.splitter_grip);
        ini.set_bool(APPEARANCE, "animate", a.animate);
        ini.set_f32(APPEARANCE, "animation_ms", a.anim_ms);
        ini.set_enum(APPEARANCE, "animation_curve", a.anim_curve);
    }
}

/// Retained INI document and the typed shell settings read from it.
pub struct SettingsFile {
    path: PathBuf,
    document: Ini,
    pub shell: ShellSettings,
}

impl SettingsFile {
    /// Loads an existing file, or creates one holding the documented defaults
    /// of the shell sections. Application sections appear in a created file on
    /// the first save.
    pub fn load(path: impl AsRef<Path>) -> Result<SettingsFile> {
        let path = path.as_ref().to_path_buf();
        let exists = path.is_file();
        let mut document = if exists { Ini::load(&path)? } else { default_document() };
        let shell = ShellSettings::from_ini(&document);

        if exists {
            crate::log_info!("config", "loaded {}", path.display());
        } else {
            shell.write_to(&mut document);
            document.save(&path)?;
            crate::log_info!("config", "created {}", path.display());
        }

        Ok(SettingsFile { path, document, shell })
    }

    /// Writes the shell settings into the retained document and saves it.
    /// Application sections are saved as the application last left them.
    pub fn save(&mut self) -> Result<()> {
        self.shell.write_to(&mut self.document);
        self.document.save(&self.path)?;
        crate::log_info!("config", "saved {}", self.path.display());
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Document as loaded, for reading application sections.
    pub fn document(&self) -> &Ini {
        &self.document
    }

    /// Document to be saved, for writing application sections.
    pub fn document_mut(&mut self) -> &mut Ini {
        &mut self.document
    }
}

/// Empty document carrying the comment lines a created file starts with.
/// Sections appear in the file in the order they are first named here.
fn default_document() -> Ini {
    let mut ini = Ini::new();
    ini.comment("", "Changes are loaded at startup and saved on clean exit.");

    ini.comment(WINDOW, "Initial client size and restored window state.");

    ini.comment(RENDER, "Vulkan construction and presentation settings.");
    ini.comment(RENDER, "Auto uses vsync to choose FIFO or the best available non-blocking mode.");
    ini.comment(RENDER, "A device index overrides a device name match.");
    ini.comment(RENDER, "frame_unlimited lifts the frame limit. A limit of 0 draws on demand only.");

    ini.comment(FONT, "Empty paths select installed system fonts.");
    ini.comment(FONT, "The atlas size is fixed for the process lifetime.");

    ini.comment(APPEARANCE, "Interface palette, metrics and interaction style.");
    ini.comment(APPEARANCE, "Colours use #RRGGBB.");
    ini
}

/// Reads a colour written as #RRGGBB, 0xRRGGBB or bare hexadecimal digits.
fn read_rgb(ini: &Ini, section: &str, key: &str, default: u32) -> u32 {
    let value = match ini.raw(section, key) {
        Some(value) => value.trim(),
        None => return default,
    };
    let digits = value
        .strip_prefix('#')
        .or_else(|| value.strip_prefix("0x"))
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);

    match u32::from_str_radix(digits, 16) {
        Ok(rgb) if rgb <= 0xFF_FFFF => rgb,
        _ => {
            crate::log_warn!("config", "[{}] {}: bad colour '{}'", section, key, value);
            default
        }
    }
}

fn write_rgb(ini: &mut Ini, section: &str, key: &str, value: u32) {
    ini.set_string(section, key, &format!("#{:06X}", value & 0xFF_FFFF));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::settings::PresentModeCfg;

    #[test]
    fn shell_sections_round_trip() {
        let mut settings = ShellSettings::default();
        settings.window.width = 1600;
        settings.render.present_mode = PresentModeCfg::Mailbox;
        settings.render.vsync = false;
        settings.accent_rgb = 0x12AB34;
        settings.ui_scale = 1.5;
        settings.frame_limit = 144;

        let mut ini = default_document();
        settings.write_to(&mut ini);
        let loaded = ShellSettings::from_ini(&Ini::parse(&ini.to_text()));

        assert_eq!(loaded.window.width, 1600);
        assert_eq!(loaded.render.present_mode, PresentModeCfg::Mailbox);
        assert!(!loaded.render.vsync);
        assert_eq!(loaded.accent_rgb, 0x12AB34);
        assert_eq!(loaded.ui_scale, 1.5);
        assert_eq!(loaded.frame_limit, 144);
    }

    #[test]
    fn a_limit_without_the_switch_reads_nought_as_unlimited() {
        let unlimited = ShellSettings::from_ini(&Ini::parse("[render]\nframe_limit = 0\n"));
        assert!(unlimited.frame_unlimited);
        let limited = ShellSettings::from_ini(&Ini::parse("[render]\nframe_limit = 90\n"));
        assert!(!limited.frame_unlimited && limited.frame_limit == 90);
        let on_demand =
            ShellSettings::from_ini(&Ini::parse("[render]\nframe_limit = 0\nframe_unlimited = false\n"));
        assert!(!on_demand.frame_unlimited && on_demand.frame_limit == 0);
        assert!(ShellSettings::from_ini(&Ini::new()).frame_unlimited);
    }

    #[test]
    fn writing_preserves_foreign_entries() {
        let mut ini = Ini::parse("[plot]\ngrid = on\n\n[window]\nextra = keep\n");
        ShellSettings::default().write_to(&mut ini);

        assert_eq!(ini.raw("plot", "grid"), Some("on"));
        assert_eq!(ini.raw("window", "extra"), Some("keep"));
    }
}