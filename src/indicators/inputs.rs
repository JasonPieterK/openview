//! Typed settings: switches, menus and colours beside plain numbers. Every value is saved in
//! `Study::params` as a number, so an indicator with typed settings is saved like any other.

use super::Rgba;
use crate::core::TIMEFRAMES;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// 1 on, 0 off.
    Switch,
    /// A whole number from the first to the second.
    Whole(f64, f64),
    /// Any number from the first to the second, and how far one step goes.
    Number(f64, f64, f64),
    /// The place in the list.
    Pick(&'static [&'static str]),
    /// Seconds of a timeframe; 0 is the chart's own.
    Timeframe,
    /// 0xRRGGBBAA.
    Colour,
}

#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub group: &'static str,
    pub name: &'static str,
    pub kind: Kind,
    pub default: f64,
    /// Shown on the line of the setting before it.
    pub beside: bool,
}

pub const fn spec(group: &'static str, name: &'static str, kind: Kind, default: f64) -> Spec {
    Spec { group, name, kind, default, beside: false }
}

/// A setting on the line of the one before it.
pub const fn beside(group: &'static str, name: &'static str, kind: Kind, default: f64) -> Spec {
    Spec { group, name, kind, default, beside: true }
}

/// Names and defaults, as `Indicator::params` holds them.
pub const fn params<const N: usize>(specs: &[Spec; N]) -> [(&'static str, f64); N] {
    let mut out = [("", 0.0); N];
    let mut i = 0;
    while i < N {
        out[i] = (specs[i].name, specs[i].default);
        i += 1;
    }
    out
}

/// A colour with Pine's transparency, 0 (solid) to 100.
pub const fn rgb(r: u8, g: u8, b: u8, transparency: u32) -> f64 {
    pack([r, g, b, ((255 * (100 - transparency) + 50) / 100) as u8])
}

pub const fn pack(c: Rgba) -> f64 {
    u32::from_be_bytes(c) as f64
}

pub fn unpack(v: f64) -> Rgba {
    (v as u32).to_be_bytes()
}

/// The timeframes an indicator can take its candles from: name and seconds.
pub fn menu() -> impl Iterator<Item = (&'static str, i64)> {
    TIMEFRAMES.into_iter().filter(|t| t.1 >= 60)
}

impl Spec {
    /// The value if it is a sound one, else the nearest sound one or the default.
    pub fn clean(&self, v: Option<f64>) -> f64 {
        let Some(v) = v.filter(|v| v.is_finite()) else { return self.default };
        match self.kind {
            Kind::Switch => f64::from(u8::from(v >= 0.5)),
            Kind::Whole(lo, hi) => v.round().clamp(lo, hi),
            Kind::Number(lo, hi, _) => v.clamp(lo, hi),
            Kind::Pick(list) if v >= 0.0 && (v as usize) < list.len() => v.floor(),
            Kind::Timeframe if v == 0.0 || menu().any(|t| t.1 as f64 == v) => v,
            Kind::Colour if (0.0..=f64::from(u32::MAX)).contains(&v) => v.floor(),
            _ => self.default,
        }
    }

    /// The value in words.
    pub fn text(&self, v: f64) -> String {
        let v = self.clean(Some(v));
        match self.kind {
            Kind::Switch => if v > 0.0 { "on" } else { "off" }.into(),
            Kind::Pick(list) => list[v as usize].into(),
            Kind::Timeframe => menu().find(|t| t.1 as f64 == v).map_or("Chart", |t| t.0).into(),
            Kind::Colour => format!("#{:08X}", v as u32),
            _ => v.to_string(),
        }
    }
}

/// Every setting of `specs`, sound, from what was saved.
pub fn clean(specs: &[Spec], saved: &[f64]) -> Vec<f64> {
    specs.iter().enumerate().map(|(i, s)| s.clean(saved.get(i).copied())).collect()
}

/// Change one setting by its group and name.
pub fn set(specs: &[Spec], values: &mut [f64], group: &str, name: &str, to: f64) {
    let at = specs.iter().position(|s| s.group == group && s.name == name);
    debug_assert!(at.is_some(), "no setting {group} / {name}");
    if let Some(v) = at.and_then(|i| values.get_mut(i)) {
        *v = to;
    }
}

/// Reads settings one after the other, in the order of the table.
pub struct Reader<'a>(pub std::slice::Iter<'a, f64>);

impl<'a> Reader<'a> {
    pub fn new(values: &'a [f64]) -> Reader<'a> {
        Reader(values.iter())
    }
    pub fn num(&mut self) -> f64 {
        self.0.next().copied().unwrap_or(0.0)
    }
    pub fn on(&mut self) -> bool {
        self.num() >= 0.5
    }
    pub fn at(&mut self) -> usize {
        self.num() as usize
    }
    pub fn colour(&mut self) -> Rgba {
        unpack(self.num())
    }
}

/// Pine's text sizes, in points.
pub const SIZES: [&str; 5] = ["Tiny", "Small", "Normal", "Large", "Huge"];
pub fn points(size: usize) -> f32 {
    [10.0, 11.5, 14.0, 18.0, 26.0][size.min(4)]
}
