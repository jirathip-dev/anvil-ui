//! Platform-independent domain models, routing, keyboard reducer, syntax highlighting,
//! theme palettes, and async `AnvilStore` backend controller.
//!
//! Pure domain modules (`fmt`, `highlight`, `keys`, `route`, `theme`) live in
//! `anvil_client` and are re-exported here as a single source of truth shared with Web and iOS.

pub(crate) use anvil_client::{fmt, highlight, keys, route, theme};

pub(crate) mod backend;
pub(crate) mod config;
pub(crate) mod controller;
pub(crate) mod pulls;
pub(crate) mod sha256;
pub(crate) mod updater;

#[cfg(test)]
mod pulls_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod updater_tests;
