// The window code names this crate the same way the tests and tools do.
extern crate self as openview;

pub mod agent;
pub mod chart_set;
pub mod cloud;
pub mod convert;
pub mod core;
pub mod errors;
pub mod custom;
pub mod draw;
pub mod feed;
pub mod indicators;
pub mod lines;
pub mod lock;
pub mod look;
pub mod mt5;
pub mod news;
pub mod oauth;
pub mod overlays;
pub mod pine;
pub mod sides;
pub mod smc;
pub mod upgrade;
pub mod state;
pub mod study;
pub mod ticks;
pub mod tiles;

mod app;
mod blur;
mod canvas;
mod kit;
pub mod update;
mod chart;
mod cue;
mod cursor;
mod extras;
mod form;
mod motion;
mod order_lines;
mod order_pad;
mod pace;
mod theme;
mod trade_lines;

#[cfg(target_os = "android")]
mod android;

#[cfg(not(target_os = "android"))]
mod desktop;
#[cfg(not(target_os = "android"))]
pub use desktop::desktop_main;
