//! Headless GPUI screenshot runner, interaction driver, and CLI harness.
//!
//! `gpui-screenshots` removes per-project boilerplate for rendering GPUI views
//! to PNG files without a display. Callers register named [`Scene`] definitions
//! on a [`Runner`], drive input and simulated time through [`Driver`], and
//! expose a consistent `cli-command-kit` CLI (`list`, `capture`, `live`) either
//! standalone via [`Runner::run`] or mounted inside a larger CLI via
//! [`subcommand`], [`register_help`], and [`Runner::dispatch`].
//!
//! The crate does not depend on any component library: pass your app's own
//! [`gpui::AssetSource`], [`Runner::init`], and [`Runner::on_appearance`]
//! callbacks.

#![deny(missing_docs)]

mod cli;
mod driver;
mod runner;
mod scene;

pub use cli::{CaptureRecord, LogicalSize, SceneInfo, Theme, fold_home, register_help, subcommand};
pub use driver::Driver;
pub use runner::{CaptureOptions, Runner};
pub use scene::Scene;
