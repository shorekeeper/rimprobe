//! Application shell: Win32 window, Vulkan renderer, TrueType text and the
//! immediate mode interface.
//!
//! The shell is a module tree rather than a crate. Its modules address each
//! other through crate root paths such as `crate::render`, so the hosting
//! crate declares this module and imports the seven modules below into its
//! root. Nothing in the tree refers to the hosting application.
//!
//! Dependencies run one way: `core` is used by everything; `platform` and
//! `config` use `core`; `render` uses those three; `font` adds `render`; `gui`
//! sits on top of all of them and on `i18n`.
//!
//! The application reaches the frame through three openings: widgets declared
//! on `gui::Frame`, rectangles reserved with `Frame::custom` and filled through
//! a `render::DrawList`, and a `render::SceneLayer` for content that needs its
//! own Vulkan pipelines.

// The tree is a library surface carried inside a binary crate. An entry point
// the current application does not call is still part of that surface.
#![allow(dead_code)]

pub mod config;
pub mod core;
pub mod font;
pub mod gui;
pub mod i18n;
pub mod platform;
pub mod render;