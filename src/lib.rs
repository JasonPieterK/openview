// The window code names this crate the same way the tests and tools do.
extern crate self as openview;

pub mod agent;
pub mod core;
pub mod custom;
pub mod draw;
pub mod feed;
pub mod indicators;
pub mod look;
pub mod overlays;
pub mod signals;
pub mod smc;
pub mod state;
pub mod relay;

mod app;
mod chart;
mod extras;
mod motion;
mod theme;

#[cfg(target_os = "android")]
mod android;

#[cfg(not(target_os = "android"))]
mod desktop;
#[cfg(not(target_os = "android"))]
pub use desktop::desktop_main;
