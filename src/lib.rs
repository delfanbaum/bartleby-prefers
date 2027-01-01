//! `bart`: a terminal project manager for long-form writing kept as plain text.

pub mod add;
pub mod build;
pub mod check;
pub mod cli;
#[cfg(all(feature = "completions", not(target_family = "wasm")))]
pub mod complete;
pub mod config;
pub mod diff;
pub mod edit;
pub mod editor;
pub mod format;
pub mod history;
pub mod ideas;
pub mod init;
mod logged;
pub mod manifest;
pub mod notes;
pub mod preview;
pub mod progress;
pub mod project;
pub mod rename;
pub mod report;
pub mod session;
pub mod settings;
pub mod status;
#[cfg(feature = "tui")]
pub mod tui;
pub mod volksbuch;
pub mod word;
pub mod workspace;
pub mod write;
