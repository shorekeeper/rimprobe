//! Rimprobe entry point.
//!
//! The crate has two parts. `shell` is the window, renderer, text and
//! interface code, written without knowledge of the calculator. Everything
//! else is the calculator. `calc` is its core and `data` holds imported
//! tables; neither depends on the shell. `plot` holds the drawing code the
//! 2D views share. `scene` is the 3D view, with Vulkan objects of its own.
//! `graph` is the 2D graphing view. `pool` holds the threads both evaluate
//! on and `batch` takes the samples of one expression on them. `workspace`,
//! `library`, `vector_sum` and `preferences` are the interface built on all
//! of them.
//!
//! Shell modules address each other through crate root paths, so they are
//! imported into the root here. That import is the whole mounting contract:
//! a host that declares the module and repeats the line below can carry the
//! same tree unchanged.
//!
//! A release build has no console window unless the `console` feature asks
//! for one; without it the log has nowhere to go and is dropped.

#![cfg_attr(all(not(debug_assertions), not(feature = "console")), windows_subsystem = "windows")]

mod app;
mod batch;
mod calc;
mod data;
mod graph;
mod library;
mod plot;
mod pool;
mod preferences;
mod scene;
mod shell;
mod vector_sum;
mod workspace;

use shell::{config, core, font, gui, i18n, platform, render};

fn main() {
    if let Err(error) = app::run() {
        eprintln!("{}", error);
        std::process::exit(1);
    }
}