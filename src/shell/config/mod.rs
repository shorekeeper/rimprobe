//! Persistent configuration.
//!
//! `Ini` stores the document without discarding unknown entries.
//! `ShellSettings` maps the sections the window, renderer, font system and
//! interface consume. The hosting application keeps its own sections in the
//! same retained document.
//!
//! `ConfigEnum` keeps file values independent of display labels. A translated
//! or reformatted control may therefore retain the same stored representation.

pub mod file;
pub mod ini;
pub mod settings;

pub use file::{FontSettings, SettingsFile, ShellSettings, WindowSettings};

/// Enumeration with a stable textual form in the settings file.
pub trait ConfigEnum: Copy + Sized {
    /// Every stored spelling, in the order a selection control lists them.
    fn variants() -> &'static [&'static str];

    /// Canonical stored spelling of this value.
    fn to_config(&self) -> &'static str;

    /// Parses a stored spelling. The argument is already trimmed and in lower
    /// case; an implementation may accept aliases beyond `variants`.
    fn from_config(value: &str) -> Option<Self>;
}