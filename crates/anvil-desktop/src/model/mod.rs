pub(crate) use anvil_client::{fmt, highlight, keys, route, theme};

pub(crate) mod backend;
pub(crate) mod config;
pub(crate) mod controller;
pub(crate) mod pulls;
pub(crate) mod sha256;
pub(crate) mod updater;

#[cfg(test)]
mod checks_live_tests;
#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod pulls_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod updater_tests;
