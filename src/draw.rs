//! Drawing tools: anchors in (time, price), geometry in screen pixels.

use crate::smc::{FibStyle, Level};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    /// Unix seconds; may lie between or beyond bars.
    pub t: i64,
    pub p: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tool {
    Trend,
    Ray,
    Extended,
    Arrow,
    HLine,
    HRay,
    VLine,
    Cross,
    Channel,
    Pitchfork,
    FibRetracement,
    FibExtension,
    FibFan,
    FibTimeZones,
    Rect,
    Highlight,
    Ellipse,
    Triangle,
    Brush,
    Text,
    PriceLabel,
    Measure,
}

impl Tool {
    pub const ALL: [Tool; 22] = [
        Tool::Trend, Tool::Ray, Tool::Extended, Tool::Arrow, Tool::HLine, Tool::HRay, Tool::VLine, Tool::Cross,
        Tool::Channel, Tool::Pitchfork, Tool::FibRetracement, Tool::FibExtension, Tool::FibFan, Tool::FibTimeZones,
        Tool::Rect, Tool::Highlight, Tool::Ellipse, Tool::Triangle, Tool::Brush, Tool::Text, Tool::PriceLabel, Tool::Measure,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Trend => "Trend line",
            Tool::Ray => "Ray",
            Tool::Extended => "Extended line",
            Tool::Arrow => "Arrow",
            Tool::HLine => "Horizontal line",
            Tool::HRay => "Horizontal ray",
            Tool::VLine => "Vertical line",
            Tool::Cross => "Cross line",
            Tool::Channel => "Parallel channel",
            Tool::Pitchfork => "Pitchfork",
            Tool::FibRetracement => "Fibonacci retracement",
            Tool::FibExtension => "Fibonacci extension",
            Tool::FibFan => "Fibonacci fan",
            Tool::FibTimeZones => "Fibonacci time zones",
            Tool::Rect => "Rectangle",
            Tool::Highlight => "Highlight",
            Tool::Ellipse => "Ellipse",
            Tool::Triangle => "Triangle",
            Tool::Brush => "Brush",
            Tool::Text => "Text",
            Tool::PriceLabel => "Price label",
            Tool::Measure => "Measure",
        }
    }

    /// Clicks needed to finish; the brush collects points while dragging.
    pub fn points(self) -> usize {
        match self {
            Tool::HLine | Tool::HRay | Tool::VLine | Tool::Cross | Tool::Text | Tool::PriceLabel => 1,
            Tool::Channel | Tool::Pitchfork | Tool::FibExtension | Tool::Triangle => 3,
            Tool::Brush => usize::MAX,
            _ => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drawing {
    pub tool: Tool,
    pub at: Vec<Anchor>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub look: Look,
}

/// How one drawing is painted. Unset colours follow the theme.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// Line colour with opacity (red, green, blue, alpha; not premultiplied).
    pub color: Option<[u8; 4]>,
    pub text: Option<[u8; 4]>,
    pub width: f32,
    /// 0 solid, 1 dashed, 2 dotted.
    pub dash: u8,
    pub locked: bool,
    /// Text size in points.
    pub size: f32,
    pub bold: bool,
    /// Colour behind the text; None has nothing behind it.
    pub back: Option<[u8; 4]>,
    /// 0 text starts at its point, 1 centred on it, 2 ends at it.
    pub align: u8,
}

impl Default for Look {
    fn default() -> Self {
        Look { color: None, text: None, width: 1.5, dash: 0, locked: false, size: 13.0, bold: false, back: None, align: 0 }
    }
}

/// Quick colours, read by the selection bar and the agent.
pub const COLOURS: [(&str, [u8; 3]); 5] = [("green", [38, 166, 91]), ("red", [229, 72, 77]), ("orange", [245, 146, 30]), ("blue", [59, 130, 246]), ("gray", [128, 134, 148])];

/// A colour given as a name from `COLOURS`, `[r,g,b]` or `[r,g,b,a]`.
pub fn parse_colour(v: &serde_json::Value) -> Result<[u8; 4], String> {
    let named = v.as_str().and_then(|s| COLOURS.iter().find(|c| c.0.eq_ignore_ascii_case(s))).map(|&(_, [r, g, b])| [r, g, b, 255]);
    let listed = v.as_array().filter(|a| a.len() == 3 || a.len() == 4).and_then(|a| {
        let mut c = [255; 4];
        for (slot, x) in c.iter_mut().zip(a) {
            *slot = u8::try_from(x.as_u64()?).ok()?;
        }
        Some(c)
    });
    named.or(listed).ok_or_else(|| format!("color is one of {}, or [r,g,b] or [r,g,b,a] with integers from 0 to 255", COLOURS.map(|c| c.0).join(", ")))
}

type P = (f32, f32);

#[derive(Debug, PartialEq)]
pub enum Prim {
    Line(P, P),
    /// A Fibonacci line, coloured by its place in the list.
    Level(P, P, usize),
    /// Translucent band between two edges, as a quad.
    Fill([P; 4]),
    /// Translucent band that the pointer does not hit.
    Wash([P; 4]),
    Path(Vec<P>),
    Label(P, String),
    /// Tinted band between two Fibonacci levels.
    Band([P; 4], usize),
    /// A level's caption, ending at the point, in the level's colour.
    /// A level's words; the flag puts them to the left of the point, not the right.
    Tag(P, String, usize, bool),
}

/// Lines, bands and captions for one set of levels between `x0` and `x1`.
fn levels(o: &mut Vec<Prim>, table: &[Level; 11], extension: bool, style: &FibStyle, (x0, x1): (f32, f32), area: Area, price_at: impl Fn(f64) -> f64, y: impl Fn(f64) -> f32) {
    let x0 = if style.extend_left { area.0 } else { x0 };
    let x1 = if style.extend_right { area.2 } else { x1 };
    let mut order: Vec<usize> = (0..table.len()).filter(|&i| if extension { table[i].ext } else { table[i].on }).collect();
    order.sort_by(|&a, &b| table[a].ratio.total_cmp(&table[b].ratio));
    let mut before: Option<f32> = None;
    for i in order {
        let p = price_at(table[i].ratio);
        let yy = y(p);
        if let (Some(b), true) = (before, style.fill) {
            o.push(Prim::Band([(x0, b), (x1, b), (x1, yy), (x0, yy)], i));
        }
        o.push(Prim::Level((x0, yy), (x1, yy), i));
        let at = if style.left { (x0.max(area.0), yy) } else { (x1.min(area.2), yy) };
        o.push(Prim::Tag(at, style.label(table[i].ratio, &num(p)), i, !style.left));
        before = Some(yy);
    }
}

/// Pixel rectangle of the chart: (left, top, right, bottom).
pub type Area = (f32, f32, f32, f32);

fn add(a: P, b: P) -> P {
    (a.0 + b.0, a.1 + b.1)
}
fn sub(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}
fn mul(a: P, k: f32) -> P {
    (a.0 * k, a.1 * k)
}
/// Extend from `a` through `b` far past the chart.
fn far(a: P, b: P) -> P {
    let d = sub(b, a);
    let len = (d.0 * d.0 + d.1 * d.1).sqrt();
    if len < 1e-3 {
        b
    } else {
        add(a, mul(d, 20_000.0 / len))
    }
}
fn quad(a: P, b: P, c: P, d: P) -> Prim {
    Prim::Fill([a, b, c, d])
}

/// `pts` are the anchors in pixels; `y` maps price to pixels.
pub fn primitives(d: &Drawing, pts: &[P], area: Area, table: &[Level; 11], style: &FibStyle, y: impl Fn(f64) -> f32) -> Vec<Prim> {
    use Prim::{Label, Line, Path};
    let (l, t, r, b) = area;
    let mut o = Vec::new();
    let Some(&a) = pts.first() else { return o };
    let z = *pts.get(1).unwrap_or(&a);
    let w = *pts.get(2).unwrap_or(&z);
    let price = |i: usize| d.at.get(i).or(d.at.last()).map(|x| x.p).unwrap_or(0.0);
    match d.tool {
        Tool::Trend => o.push(Line(a, z)),
        Tool::Ray => o.push(Line(a, far(a, z))),
        Tool::Extended => o.push(Line(far(z, a), far(a, z))),
        Tool::Arrow => {
            o.push(Line(a, z));
            let v = sub(a, z);
            let len = (v.0 * v.0 + v.1 * v.1).sqrt().max(1e-3);
            let u = mul(v, 10.0 / len);
            o.push(Line(z, add(z, (u.0 - u.1 * 0.5, u.1 + u.0 * 0.5))));
            o.push(Line(z, add(z, (u.0 + u.1 * 0.5, u.1 - u.0 * 0.5))));
        }
        Tool::HLine => {
            o.push(Line((l, a.1), (r, a.1)));
            o.push(Label((r - 4.0, a.1), named(&d.text, price(0))));
        }
        Tool::HRay => o.push(Line(a, (r, a.1))),
        Tool::VLine => o.push(Line((a.0, t), (a.0, b))),
        Tool::Cross => {
            o.push(Line((l, a.1), (r, a.1)));
            o.push(Line((a.0, t), (a.0, b)));
        }
        Tool::Channel => {
            o.push(Line(a, z));
            if pts.len() > 2 {
                // Offset the base line vertically so it passes through the third point.
                let along = if (z.0 - a.0).abs() < 1e-3 { 0.0 } else { (w.0 - a.0) / (z.0 - a.0) };
                let off = (0.0, w.1 - (a.1 + (z.1 - a.1) * along));
                o.push(Line(add(a, off), add(z, off)));
                o.push(quad(a, z, add(z, off), add(a, off)));
            }
        }
        Tool::Pitchfork => {
            if pts.len() > 2 {
                let mid = mul(add(z, w), 0.5);
                let dir = sub(mid, a);
                o.push(Line(a, far(a, mid)));
                for s in [z, w] {
                    o.push(Line(s, far(s, add(s, dir))));
                }
                o.push(Line(z, w));
            } else {
                o.push(Line(a, z));
            }
        }
        Tool::FibRetracement => {
            o.push(Line(a, z));
            // 0 sits at the second anchor, 1 at the first, as on TradingView.
            let (from, to) = if style.reverse { (price(1), price(0)) } else { (price(0), price(1)) };
            levels(&mut o, table, false, style, (a.0.min(z.0), a.0.max(z.0)), area, |k| to + (from - to) * k, &y);
        }
        Tool::FibExtension => {
            o.push(Line(a, z));
            if pts.len() > 2 {
                o.push(Line(z, w));
                let step = if style.reverse { price(0) - price(1) } else { price(1) - price(0) };
                levels(&mut o, table, true, style, (w.0, w.0 + (z.0 - a.0).abs().max(120.0)), area, |k| price(2) + step * k, &y);
            }
        }
        Tool::FibFan => {
            o.push(Line(a, z));
            for k in [0.382, 0.5, 0.618] {
                let q = (z.0, a.1 + (z.1 - a.1) * k);
                o.push(Line(a, far(a, q)));
            }
        }
        Tool::FibTimeZones => {
            let unit = z.0 - a.0;
            o.push(Line((a.0, t), (a.0, b)));
            for k in [1.0, 2.0, 3.0, 5.0, 8.0, 13.0, 21.0, 34.0] {
                let x = a.0 + unit * k;
                o.push(Line((x, t), (x, b)));
                o.push(Label((x, b - 14.0), format!("{k}")));
            }
        }
        Tool::Rect => {
            o.push(Line(a, (z.0, a.1)));
            o.push(Line((z.0, a.1), z));
            o.push(Line(z, (a.0, z.1)));
            o.push(Line((a.0, z.1), a));
            o.push(quad(a, (z.0, a.1), z, (a.0, z.1)));
        }
        Tool::Highlight => {
            o.push(Line((l, a.1), (r, a.1)));
            o.push(Line((l, z.1), (r, z.1)));
            o.push(Prim::Wash([(l, a.1), (r, a.1), (r, z.1), (l, z.1)]));
        }
        Tool::Ellipse => {
            let c = mul(add(a, z), 0.5);
            let (rx, ry) = ((z.0 - a.0) / 2.0, (z.1 - a.1) / 2.0);
            let ring = (0..=64).map(|i| {
                let th = i as f32 / 64.0 * std::f32::consts::TAU;
                (c.0 + rx * th.cos(), c.1 + ry * th.sin())
            });
            o.push(Path(ring.collect()));
        }
        Tool::Triangle => {
            o.push(Line(a, z));
            if pts.len() > 2 {
                o.push(Line(z, w));
                o.push(Line(w, a));
            }
        }
        Tool::Brush => o.push(Path(pts.to_vec())),
        Tool::Text => o.push(Label(a, d.text.clone())),
        Tool::PriceLabel => {
            o.push(Line(a, (a.0 + 24.0, a.1)));
            o.push(Label((a.0 + 28.0, a.1), named(&d.text, price(0))));
        }
        Tool::Measure => {
            o.push(quad(a, (z.0, a.1), z, (a.0, z.1)));
            o.push(Line(a, z));
            let (p0, p1) = (price(0), price(1));
            let pct = if p0 != 0.0 { (p1 - p0) / p0 * 100.0 } else { 0.0 };
            let secs = d.at.get(1).map(|x| x.t - d.at[0].t).unwrap_or(0);
            o.push(Label(z, format!("{}  {pct:+.2}%  {}", num(p1 - p0), span(secs))));
        }
    }
    o
}

/// The person's words and the price as one label, so neither covers the other.
fn named(text: &str, price: f64) -> String {
    if text.is_empty() {
        num(price)
    } else {
        format!("{text}  {}", num(price))
    }
}

/// Price with as many decimals as its size needs.
fn num(p: f64) -> String {
    let a = p.abs();
    let d = if a >= 1000.0 { 2 } else if a >= 10.0 { 3 } else if a >= 0.1 { 5 } else { 8 };
    format!("{p:.d$}")
}

fn span(s: i64) -> String {
    let a = s.abs();
    let sign = if s < 0 { "-" } else { "" };
    if a >= 86400 {
        format!("{sign}{}d {}h", a / 86400, a % 86400 / 3600)
    } else if a >= 3600 {
        format!("{sign}{}h {}m", a / 3600, a % 3600 / 60)
    } else {
        format!("{sign}{}m", a / 60)
    }
}

fn seg_dist(p: P, a: P, b: P) -> f32 {
    let (d, q) = (sub(b, a), sub(p, a));
    let l2 = d.0 * d.0 + d.1 * d.1;
    let k = if l2 == 0.0 { 0.0 } else { ((q.0 * d.0 + q.1 * d.1) / l2).clamp(0.0, 1.0) };
    let e = sub(q, mul(d, k));
    (e.0 * e.0 + e.1 * e.1).sqrt()
}

/// Is the pointer on any stroke or label of the drawing?
fn inside(p: P, q: &[P; 4]) -> bool {
    let mut odd = false;
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 3) % 4]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            odd = !odd;
        }
    }
    odd
}

pub fn hit(prims: &[Prim], p: P) -> bool {
    prims.iter().any(|s| match s {
        Prim::Line(a, b) | Prim::Level(a, b, _) => seg_dist(p, *a, *b) <= 6.0,
        Prim::Path(v) => v.windows(2).any(|w| seg_dist(p, w[0], w[1]) <= 6.0),
        Prim::Label(a, t) => p.0 >= a.0 - 4.0 && p.0 <= a.0 + 7.5 * t.lines().map(str::len).max().unwrap_or(0) as f32 && p.1 >= a.1 - 18.0 * t.lines().count().max(1) as f32 && p.1 <= a.1 + 9.0,
        Prim::Tag(a, t, _, before) => {
            let wide = 7.0 * t.len() as f32;
            let from = if *before { a.0 - wide - 8.0 } else { a.0 };
            p.0 >= from && p.0 <= from + wide + 8.0 && (p.1 - a.1 + 7.0).abs() <= 9.0
        }
        Prim::Fill(q) | Prim::Band(q, _) => inside(p, q),
        // A full-width band must not take the drag that moves the chart.
        Prim::Wash(_) => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_draws_and_can_be_picked() {
        for tool in Tool::ALL {
            let n = tool.points().min(4);
            let at: Vec<Anchor> = (0..n).map(|i| Anchor { t: 60 * i as i64, p: 100.0 + i as f64 }).collect();
            let d = Drawing { tool, at, text: "note".into(), look: Default::default() };
            let pts: Vec<P> = (0..n).map(|i| (100.0 + 50.0 * i as f32, 200.0 - 20.0 * i as f32 * i as f32)).collect();
            let prims = primitives(&d, &pts, (0.0, 0.0, 800.0, 400.0), &crate::smc::LEVELS, &FibStyle::drawn(), |p| (500.0 - p * 3.0) as f32);
            assert!(!prims.is_empty(), "{tool:?}");
            let on = match &prims.iter().find(|s| !matches!(s, Prim::Fill(_) | Prim::Wash(_) | Prim::Band(..))).unwrap() {
                Prim::Line(a, b) | Prim::Level(a, b, _) => ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0),
                Prim::Path(v) => v[0],
                Prim::Label(a, _) => *a,
                Prim::Tag(a, _, _, before) => (if *before { a.0 - 12.0 } else { a.0 + 12.0 }, a.1 - 6.0),
                Prim::Fill(_) | Prim::Wash(_) | Prim::Band(..) => unreachable!(),
            };
            assert!(hit(&prims, on), "{tool:?}");
        }
    }

    #[test]
    fn highlight_spans_the_width_and_is_picked_by_its_edges() {
        let d = Drawing { tool: Tool::Highlight, at: vec![Anchor { t: 0, p: 100.0 }, Anchor { t: 60, p: 200.0 }], text: String::new(), look: Default::default() };
        let prims = primitives(&d, &[(300.0, 100.0), (400.0, 200.0)], (10.0, 0.0, 800.0, 400.0), &crate::smc::LEVELS, &FibStyle::drawn(), |p| p as f32);
        assert!(prims.contains(&Prim::Wash([(10.0, 100.0), (800.0, 100.0), (800.0, 200.0), (10.0, 200.0)])));
        assert!(hit(&prims, (50.0, 100.0)) && hit(&prims, (700.0, 200.0)));
        assert!(!hit(&prims, (350.0, 150.0)));
    }

    #[test]
    fn words_stand_left_of_the_price() {
        assert_eq!(named("", 100.0), "100.000");
        assert_eq!(named("Range top", 50704.68), "Range top  50704.68");
    }

    #[test]
    fn colours_parse_or_are_refused() {
        use serde_json::json;
        assert_eq!(parse_colour(&json!("Green")), Ok([38, 166, 91, 255]));
        assert_eq!(parse_colour(&json!([1, 2, 3])), Ok([1, 2, 3, 255]));
        assert_eq!(parse_colour(&json!([0, 255, 3, 4])), Ok([0, 255, 3, 4]));
        for bad in [json!("pink"), json!([256, 0, 0]), json!([-1, 0, 0]), json!([1.5, 0, 0]), json!([1, 2]), json!([1, 2, 3, 4, 5]), json!(7)] {
            assert!(parse_colour(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn fib_levels_run_from_second_anchor_to_first() {
        let d = Drawing { tool: Tool::FibRetracement, at: vec![Anchor { t: 0, p: 100.0 }, Anchor { t: 60, p: 200.0 }], text: String::new(), look: Default::default() };
        let prims = primitives(&d, &[(0.0, 100.0), (60.0, 0.0)], (0.0, 0.0, 100.0, 100.0), &crate::smc::LEVELS, &FibStyle::drawn(), |p| (200.0 - p) as f32);
        let labels: Vec<&str> = prims.iter().filter_map(|p| if let Prim::Tag(_, s, _, _) = p { Some(s.as_str()) } else { None }).collect();
        assert!(labels.contains(&"0.618(138.200)"), "{labels:?}");
        let flipped = FibStyle { reverse: true, fill: false, ratio: false, ..FibStyle::drawn() };
        let prims = primitives(&d, &[(0.0, 100.0), (60.0, 0.0)], (0.0, 0.0, 100.0, 100.0), &crate::smc::LEVELS, &flipped, |p| (200.0 - p) as f32);
        assert!(prims.iter().any(|p| matches!(p, Prim::Tag(at, s, _, true) if s == "161.800" && at.0 == 60.0)));
        assert!(!prims.iter().any(|p| matches!(p, Prim::Band(..))));
    }
}
