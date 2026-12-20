//! Platform-independent domain models, routing, keyboard reducer, markdown, syntax highlighting,
//! theme palettes, and async `AnvilStore` backend controller.

pub(crate) mod backend;
pub(crate) mod config;
pub(crate) mod controller;
pub(crate) mod fmt;
pub(crate) mod highlight;
pub(crate) mod keys;
pub(crate) mod markdown;
pub(crate) mod route;
pub(crate) mod sha256;
pub(crate) mod theme;
pub(crate) mod updater;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod updater_tests;
