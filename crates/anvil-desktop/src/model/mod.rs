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
pub(crate) mod theme;

#[cfg(test)]
mod tests;
