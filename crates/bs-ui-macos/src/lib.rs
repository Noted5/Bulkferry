//! The window on macOS. What it shows and does is decided in modules that know nothing of macOS, and `appkit` draws it.

pub mod links;
pub mod model;
pub mod page;
#[cfg(any(test, feature = "pictures"))]
pub mod samples;
pub mod screens;
pub mod settings;
#[cfg(test)]
mod tests;

#[cfg(target_os = "macos")]
pub mod appkit;
