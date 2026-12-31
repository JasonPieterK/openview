//! The Ledger design system: quiet graphite, hairlines, numbers first.

use eframe::egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub panel2: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub mute: Color32,
    pub accent: Color32,
    pub on: Color32,
    pub up: Color32,
    pub down: Color32,
    pub series: [Color32; 6],
    /// Candle body, wick and border for rising and falling bars.
    pub candle: [[Color32; 3]; 2],
    pub cross: [Color32; 2],
}

impl Palette {
    /// The theme with the user's own colours on top.
    pub fn with(mut self, look: &openview::look::Look) -> Palette {
        let get = |k: &str, or: Color32| look.get(k).map_or(or, |c| Color32::from_rgb(c[0], c[1], c[2]));
        self.up = get("up_body", self.up);
        self.down = get("down_body", self.down);
        let [[ub, uw, ue], [db, dw, de]] = self.candle;
        let (ub, db) = (get("up_body", ub), get("down_body", db));
        self.candle = [
            [ub, get("up_wick", get("up_body", uw)), get("up_border", get("up_body", ue))],
            [db, get("down_wick", get("down_body", dw)), get("down_border", get("down_body", de))],
        ];
        self.panel = get("background", self.panel);
        self.line = get("grid", self.line);
        self.ink = get("text", self.ink);
        self.accent = get("accent", self.accent);
        self.cross = [get("ma_fast", self.cross[0]), get("ma_slow", self.cross[1])];
        for (i, s) in self.series.iter_mut().enumerate() {
            *s = get(&format!("line{}", i + 1), *s);
        }
        self
    }
    /// The colour a slot has now, for the colour pickers.
    pub fn slot(&self, id: &str) -> Color32 {
        match id {
            "up_body" => self.candle[0][0],
            "up_wick" => self.candle[0][1],
            "up_border" => self.candle[0][2],
            "down_body" => self.candle[1][0],
            "down_wick" => self.candle[1][1],
            "down_border" => self.candle[1][2],
            "background" => self.panel,
            "grid" => self.line,
            "text" => self.ink,
            "accent" => self.accent,
            "ma_fast" => self.cross[0],
            "ma_slow" => self.cross[1],
            _ => id.strip_prefix("line").and_then(|n| n.parse::<usize>().ok()).and_then(|n| self.series.get(n - 1)).copied().unwrap_or(self.ink),
        }
    }
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Buy is blue and sell is red, whatever the candle colours are.
pub const BUY: Color32 = rgb(0x2962FF);
pub const SELL: Color32 = rgb(0xF23645);

/// The person's own colours for sell and buy, as 0xRRGGBB; over 24 bits is none.
static SIDES: [std::sync::atomic::AtomicU32; 2] = [const { std::sync::atomic::AtomicU32::new(u32::MAX) }; 2];

pub fn set_sides(sell: Option<[u8; 4]>, buy: Option<[u8; 4]>) {
    for (at, c) in SIDES.iter().zip([sell, buy]) {
        at.store(c.map_or(u32::MAX, |c| u32::from_be_bytes([0, c[0], c[1], c[2]])), std::sync::atomic::Ordering::Relaxed);
    }
}

fn own_side(buy: bool) -> Option<Color32> {
    let v = SIDES[usize::from(buy)].load(std::sync::atomic::Ordering::Relaxed);
    (v <= 0xFF_FFFF).then(|| rgb(v))
}

/// Buy or sell as a fill or a line, in the person's colour.
pub fn side(buy: bool) -> Color32 {
    own_side(buy).unwrap_or(if buy { BUY } else { SELL })
}

/// WCAG 2 contrast ratio of two opaque colours.
fn contrast(a: Color32, b: Color32) -> f32 {
    let light = |c: Color32| {
        let f = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    };
    let (x, y) = (light(a), light(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `c` moved towards white or black just enough to be read as text.
pub fn readable(c: Color32, dark: bool) -> Color32 {
    let (ground, end) = if dark { (rgb(0x24372F), Color32::WHITE) } else { (rgb(0xD5DAE2), Color32::BLACK) };
    (0..=20).map(|k| c.lerp_to_gamma(end, k as f32 / 20.0)).find(|c| contrast(*c, ground) >= 4.5).unwrap_or(end)
}

/// Buy and sell as small text or a badge: `BUY` and `SELL` are fills under white ink, too dim to read as text.
pub fn side_text(buy: bool, dark: bool) -> Color32 {
    if let Some(c) = own_side(buy) {
        return readable(c, dark);
    }
    rgb(match (buy, dark) {
        (true, true) => 0x85ACFF,
        (false, true) => 0xFF8791,
        (true, false) => 0x1A47C2,
        (false, false) => 0xA8202E,
    })
}

pub const DARK: Palette = Palette {
    bg: rgb(0x0A0A0A),
    panel: rgb(0x111111),
    panel2: rgb(0x1B1B1B),
    line: rgb(0x2B2B2B),
    ink: rgb(0xE6E6E6),
    mute: rgb(0x969696),
    accent: rgb(0xD4D4D4),
    on: rgb(0x0A0A0A),
    up: rgb(0x3FA97C),
    down: rgb(0xDF6E65),
    candle: [[rgb(0x3FA97C); 3], [rgb(0xD8655C); 3]],
    cross: [rgb(0xF23645), rgb(0xFBC02D)],
    series: [rgb(0xD9A441), rgb(0x9B8CF0), rgb(0xB8B8B8), rgb(0xD97FB0), rgb(0x8FB35A), rgb(0xA3A3A3)],
};

pub const LIGHT: Palette = Palette {
    bg: rgb(0xDADADA),
    panel: rgb(0xFFFFFF),
    panel2: rgb(0xF1F1F1),
    line: rgb(0xDADADA),
    ink: rgb(0x171717),
    mute: rgb(0x5A5A5A),
    accent: rgb(0x1F1F1F),
    on: rgb(0xFFFFFF),
    up: rgb(0x08593D),
    down: rgb(0x9E241C),
    candle: [[rgb(0x0F7A55); 3], [rgb(0xC0362C); 3]],
    cross: [rgb(0xF23645), rgb(0xFBC02D)],
    series: [rgb(0x9A5B00), rgb(0x6B3FC0), rgb(0x5F5F5F), rgb(0xA8326F), rgb(0x4A6B12), rgb(0x525252)],
};

/// The chart keeps the blue-leaning set; only the frame around it is gray.
const CHART_DARK: Palette = Palette {
    bg: rgb(0x111418),
    panel: rgb(0x171B21),
    panel2: rgb(0x1F242C),
    line: rgb(0x2A313B),
    ink: rgb(0xE3E7EC),
    mute: rgb(0x8C96A3),
    accent: rgb(0x5B8DEF),
    on: rgb(0x0B1220),
    series: [rgb(0xD9A441), rgb(0x9B8CF0), rgb(0x45B5C4), rgb(0xD97FB0), rgb(0x8FB35A), rgb(0x5B8DEF)],
    ..DARK
};
const CHART_LIGHT: Palette = Palette {
    bg: rgb(0xD5DAE2),
    panel: rgb(0xFFFFFF),
    panel2: rgb(0xEDF1F7),
    line: rgb(0xD5DAE2),
    ink: rgb(0x17202E),
    mute: rgb(0x4E586A),
    accent: rgb(0x2457C5),
    on: rgb(0xFFFFFF),
    series: [rgb(0x9A5B00), rgb(0x6B3FC0), rgb(0x0B7285), rgb(0xA8326F), rgb(0x4A6B12), rgb(0x2457C5)],
    ..LIGHT
};

pub const FAMILIES: [&str; 4] = ["Gray", "Black and yellow", "Green", "Violet"];

/// The soft gradient of the theme in use: its two ends and the ink that reads on it.
/// Only for popup icons, loading bars, the account card and the fill under an area chart.
pub fn soft(light: f32) -> ([Color32; 2], Color32) {
    soft_of(FAMILY.load(std::sync::atomic::Ordering::Relaxed), light)
}

/// The same gradient as drawn on the chart, where the first theme stays blue.
pub fn chart_soft(light: f32) -> [Color32; 2] {
    let k = FAMILY.load(std::sync::atomic::Ordering::Relaxed);
    if k % 4 != 0 {
        return soft_of(k, light).0;
    }
    [rgb(0x7393D6).lerp_to_gamma(rgb(0xB9CEF5), light), rgb(0x6FB5C9).lerp_to_gamma(rgb(0xB8E2EB), light)]
}

fn soft_of(k: u8, light: f32) -> ([Color32; 2], Color32) {
    // (dark from, dark to, light from, light to), one row per theme.
    const SOFT: [[u32; 4]; 4] = [
        [0x4A4A4A, 0x6E6E6E, 0xD6D6D6, 0xEDEDED],
        [0xD9BC6A, 0xDB9A72, 0xF1DFA6, 0xF3C9AC],
        [0x72BE9B, 0x6FB8B2, 0xBCE5D0, 0xB4E2DE],
        [0x9F92D6, 0xCF93B8, 0xD3CBF2, 0xF2CBE0],
    ];
    let [a, b, c, d] = SOFT[usize::from(k) % 4].map(rgb);
    // The grays are dark enough to need light ink in the dark theme; the colours need dark ink.
    let dark_ink = if k % 4 == 0 { rgb(0xF2F2F2) } else { rgb(0x111111) };
    ([a.lerp_to_gamma(c, light), b.lerp_to_gamma(d, light)], dark_ink.lerp_to_gamma(rgb(0x171717), light))
}

/// The theme in use, read by `blend`.
pub static FAMILY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Rising bar, falling bar, then the six indicator lines, per theme: dark, light.
#[rustfmt::skip]
const INKS: [[[u32; 8]; 2]; 4] = [
    [[0xBDBDBD, 0xD8655C, 0xE5E5E5, 0xD9A441, 0x8F8F8F, 0xD97FB0, 0x8FB35A, 0xC7C7C7],
     [0x454545, 0xC0362C, 0x262626, 0xB45309, 0x7A7A7A, 0xA8326F, 0x4A6B12, 0x525252]],
    [[0xFFD60A, 0x8A8A8A, 0xFFD60A, 0xFFF3B0, 0xFFA630, 0xBFA640, 0xE5E5E5, 0xFF8C42],
     [0x8A6A00, 0x5F6368, 0x8A6A00, 0x3F3F46, 0xB45309, 0x5C4A00, 0x78716C, 0xA16207]],
    [[0x3DD68C, 0xD8655C, 0x3DD68C, 0xA7F3C8, 0x2DD4BF, 0xA3E635, 0x5EEAD4, 0xD9F99D],
     [0x0B7A4B, 0xC0362C, 0x0B7A4B, 0x065F46, 0x0F766E, 0x4D7C0F, 0x115E59, 0x166534]],
    [[0xB197FC, 0xF472B6, 0xB197FC, 0xF0ABFC, 0x818CF8, 0xE879F9, 0xC4B5FD, 0xF9A8D4],
     [0x6741D9, 0xBE185D, 0x6741D9, 0xA21CAF, 0x4338CA, 0x9D174D, 0x5B21B6, 0x7E22CE]],
];

/// The first theme's bars and lines on the chart: dark, light.
#[rustfmt::skip]
const CHART_INKS: [[u32; 8]; 2] = [
    [0x5B8DEF, 0xD8655C, 0x5B8DEF, 0x93C5FD, 0x38BDF8, 0x818CF8, 0x2DD4BF, 0xC7D2FE],
    [0x2457C5, 0xC0362C, 0x2457C5, 0x0369A1, 0x4338CA, 0x0F766E, 0x1E3A8A, 0x3B82F6],
];

/// One of the four colour themes, dark or light. Bars and indicator lines follow
/// it; money, buy and sell keep their own colours.
pub fn family(k: u8, dark: bool) -> Palette {
    themed(k, dark, false)
}

fn themed(k: u8, dark: bool, chart: bool) -> Palette {
    let base = match (chart, dark) {
        (false, true) => DARK,
        (false, false) => LIGHT,
        (true, true) => CHART_DARK,
        (true, false) => CHART_LIGHT,
    };
    let k = if k < 4 { k as usize } else { 0 };
    let mut inks = INKS[k][usize::from(!dark)];
    if chart && k == 0 {
        inks = CHART_INKS[usize::from(!dark)];
    }
    let [up, down, s1, s2, s3, s4, s5, s6] = inks.map(rgb);
    // The first theme's candles on the chart are the person's TradingView ones: body, wick,
    // border. Its dark wicks would not show on a dark ground, so there they are light.
    let candle = match (chart && k == 0, dark) {
        (true, false) => [[0x9575CD, 0x311B92, 0x311B92], [0xF7525F, 0x801922, 0x801922]].map(|c| c.map(rgb)),
        (true, true) => [[0x9575CD, 0xB8A1E3, 0xB8A1E3], [0xF7525F, 0xFB8A93, 0xFB8A93]].map(|c| c.map(rgb)),
        _ => [[up; 3], [down; 3]],
    };
    let base = Palette { candle, series: [s1, s2, s3, s4, s5, s6], cross: [s1, s2], ..base };
    // (bg, panel, panel2, line, accent, on accent)
    let [bg, panel, panel2, line, accent, on] = match (k, dark) {
        (1, true) => [0x0A0A0A, 0x121212, 0x1C1C1C, 0x2A2A2A, 0xFFD60A, 0x141000],
        (1, false) => [0xEFEBDD, 0xFFFFFF, 0xF7F3E4, 0xE4DDC6, 0x7C5F00, 0xFFFFFF],
        (2, true) => [0x0C1411, 0x111C18, 0x192823, 0x24372F, 0x3DD68C, 0x04150D],
        (2, false) => [0xDCE8E1, 0xFFFFFF, 0xECF5F0, 0xD3E3DA, 0x096B41, 0xFFFFFF],
        (3, true) => [0x121019, 0x191622, 0x231F31, 0x302B42, 0xB197FC, 0x140C2B],
        (3, false) => [0xE3DEEF, 0xFFFFFF, 0xF2EEFA, 0xDDD6EE, 0x6741D9, 0xFFFFFF],
        _ => return base,
    }
    .map(rgb);
    Palette { bg, panel, panel2, line, accent, on, ..base }
}

/// `light` is 0 (dark) or 1 (light). Values between snap to the nearer: a half-mixed theme is grey on grey.
pub fn blend(light: f32) -> Palette {
    mixed(light, false)
}

/// The colours of the chart itself.
pub fn chart(light: f32) -> Palette {
    mixed(light, true)
}

fn mixed(light: f32, chart: bool) -> Palette {
    let light = light.round();
    let m = |a: Color32, b: Color32| a.lerp_to_gamma(b, light);
    let k = FAMILY.load(std::sync::atomic::Ordering::Relaxed);
    let (d, l) = (themed(k, true, chart), themed(k, false, chart));
    let mut series = d.series;
    for (s, t) in series.iter_mut().zip(l.series) {
        *s = m(*s, t);
    }
    Palette {
        bg: m(d.bg, l.bg),
        panel: m(d.panel, l.panel),
        panel2: m(d.panel2, l.panel2),
        line: m(d.line, l.line),
        ink: m(d.ink, l.ink),
        mute: m(d.mute, l.mute),
        accent: m(d.accent, l.accent),
        on: m(d.on, l.on),
        up: m(d.up, l.up),
        down: m(d.down, l.down),
        series,
        candle: std::array::from_fn(|i| std::array::from_fn(|k| m(d.candle[i][k], l.candle[i][k]))),
        cross: [m(d.cross[0], l.cross[0]), m(d.cross[1], l.cross[1])],
    }
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}
pub fn ui_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    for (name, bytes) in [
        ("plex", &include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf")[..]),
        ("plex-semi", &include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf")[..]),
        ("plex-mono", &include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf")[..]),
    ] {
        f.font_data.insert(name.into(), FontData::from_static(bytes).into());
    }
    f.families.entry(FontFamily::Proportional).or_default().insert(0, "plex".into());
    f.families.entry(FontFamily::Monospace).or_default().insert(0, "plex-mono".into());
    egui_phosphor::add_to_fonts(&mut f, egui_phosphor::Variant::Regular);
    let mut semi = vec!["plex-semi".to_string()];
    semi.extend(f.families[&FontFamily::Proportional].clone());
    f.families.insert(FontFamily::Name("semibold".into()), semi);
    ctx.set_fonts(f);
}

/// The Windows font that has a character the built-in fonts lack.
fn system_font(c: char) -> Option<&'static str> {
    match u32::from(c) {
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => Some("malgun.ttf"),
        0x2E80..=0x312F | 0x3190..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF => Some("msyh.ttc"),
        0x1F000..=0x1FAFF => Some("seguisym.ttf"),
        _ => None,
    }
}

/// Call with text that may hold Chinese, Japanese, Korean or emoji. The font is read
/// the first time only, as the last fallback; a missing file is not tried again.
pub fn need_glyphs(ctx: &egui::Context, text: &str) {
    if !cfg!(windows) || text.is_ascii() {
        return;
    }
    for file in text.chars().filter_map(system_font) {
        let id = egui::Id::unique(("system-font", file));
        if ctx.data(|d| d.get_temp::<bool>(id)).is_some() {
            continue;
        }
        ctx.data_mut(|d| d.insert_temp(id, true));
        let windows = std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into());
        let Ok(bytes) = std::fs::read(std::path::Path::new(&windows).join("Fonts").join(file)) else { continue };
        let families = [FontFamily::Proportional, FontFamily::Monospace, FontFamily::Name("semibold".into())]
            .map(|family| InsertFontFamily { family, priority: FontPriority::Lowest });
        ctx.add_font(FontInsert::new(file, FontData::from_owned(bytes), families.to_vec()));
        ctx.request_repaint();
    }
}

/// How solid a popup is while the blurred picture of the window lies behind it.
pub const GLASS: f32 = 0.82;

/// The box of something that floats with nothing blurred behind it.
pub fn solid(style: &egui::Style) -> egui::Frame {
    egui::Frame::popup(style).fill(style.visuals.window_fill.to_opaque())
}

pub fn apply(ctx: &egui::Context, light: f32, motion: bool, look: &openview::look::Look, compact: bool, corners: u8) {
    let round = [16u8, 9, 2][usize::from(corners.min(2))];
    let p = blend(light).with(look);
    let dark = light < 0.5;
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let radius = CornerRadius::same(round.min(10));
    v.panel_fill = p.panel;
    v.window_fill = p.panel2;
    v.extreme_bg_color = p.bg;
    v.faint_bg_color = p.panel2;
    v.window_stroke = Stroke::NONE;
    v.window_corner_radius = CornerRadius::same(round);
    v.window_shadow = egui::Shadow { offset: [0, 14], blur: 34, spread: 0, color: Color32::from_black_alpha(if dark { 120 } else { 45 }) };
    v.popup_shadow = egui::Shadow { offset: [0, 8], blur: 20, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 38 }) };
    v.menu_corner_radius = CornerRadius::same(round.min(12));
    v.selection.bg_fill = p.accent.gamma_multiply(0.22);
    // The colour is used for selected text, the width for the outline of a focused text box.
    v.selection.stroke = Stroke::new(1.5, p.accent);
    v.hyperlink_color = p.accent;
    // Headings and help text. A text colour of the user's own still decides them.
    v.weak_text_color = (!look.contains_key("text")).then_some(p.mute);
    for (w, fill) in [
        (&mut v.widgets.noninteractive, p.panel),
        (&mut v.widgets.inactive, p.panel2),
        (&mut v.widgets.hovered, p.line),
        (&mut v.widgets.active, p.line),
        (&mut v.widgets.open, p.panel2),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.corner_radius = radius;
        w.fg_stroke = Stroke::new(1.0, p.ink);
        w.bg_stroke = Stroke::NONE;
        w.expansion = 0.0;
    }
    // Just enough to feel a press; more makes neighbours look as if they jump.
    v.widgets.hovered.expansion = 0.5;
    v.widgets.active.expansion = 0.0;
    // egui draws the keyboard's focus in the `active` style: this is its ring.
    v.widgets.active.bg_stroke = Stroke::new(1.5, p.accent);
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    // Checkboxes and sliders use bg_fill: keep them visible on popups.
    v.widgets.inactive.bg_fill = p.line;
    v.widgets.noninteractive.bg_stroke = Stroke::NONE;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.ink);
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        // Menus, lists, tooltips and switch knobs.
        // Words are not text boxes: the pointer stays an arrow over them.
        s.interaction.selectable_labels = false;
        s.animation_time = if motion { crate::motion::MENU } else { 0.0 };
        s.spacing.item_spacing = egui::vec2(6.0, if compact { 3.0 } else { 6.0 });
        s.spacing.button_padding = egui::vec2(8.0, 5.0);
        // A finger needs 44, whatever the density.
        s.spacing.interact_size.y = if cfg!(target_os = "android") { 44.0 } else if compact { 24.0 } else { 28.0 };
        s.text_styles.insert(egui::TextStyle::Body, ui_font(13.5));
        s.text_styles.insert(egui::TextStyle::Button, ui_font(13.5));
        s.text_styles.insert(egui::TextStyle::Small, ui_font(11.5));
        s.text_styles.insert(egui::TextStyle::Heading, bold(16.0));
        s.text_styles.insert(egui::TextStyle::Monospace, mono(12.5));
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn chart_is_blue_and_the_frame_gray() {
        let gray = |c: eframe::egui::Color32| c.r() == c.g() && c.g() == c.b();
        let (ui, chart) = (super::family(0, true), super::themed(0, true, true));
        assert!(gray(ui.panel) && gray(ui.accent));
        assert!(!gray(chart.panel) && chart.candle[0][0].b() > chart.candle[0][0].r());
    }

    use super::contrast;

    #[test]
    fn any_buy_or_sell_colour_reads_as_text() {
        for v in [0x000000, 0xFFFFFF, 0x2962FF, 0xF23645, 0xFFEB3B, 0x808080, 0x089981] {
            for dark in [true, false] {
                let p = super::themed(0, dark, false);
                for ground in [p.bg, p.panel, p.panel2] {
                    assert!(contrast(super::readable(super::rgb(v), dark), ground) >= 4.5, "{v:06X} dark={dark}");
                }
            }
        }
    }

    #[test]
    fn text_colours_read_on_every_ground() {
        for k in 0..4u8 {
            for (dark, chart) in [(true, false), (false, false), (true, true), (false, true)] {
                let p = super::themed(k, dark, chart);
                for (name, c) in [("mute", p.mute), ("up", p.up), ("down", p.down), ("accent", p.accent)] {
                    for ground in [p.bg, p.panel, p.panel2] {
                        assert!(contrast(c, ground) >= 4.5, "{k} dark={dark} chart={chart} {name}: {}", contrast(c, ground));
                    }
                }
                // Money on its own tint, in the light theme.
                if !dark {
                    for c in [p.up, p.down] {
                        for ground in [p.panel, p.panel2] {
                            let tint = ground.lerp_to_gamma(c, 0.16);
                            assert!(contrast(c, tint) >= 4.5, "{k} chart={chart} tint: {}", contrast(c, tint));
                        }
                    }
                }
                for buy in [true, false] {
                    for ground in [p.bg, p.panel, p.panel2] {
                        assert!(contrast(super::side_text(buy, dark), ground) >= 4.5, "{k} dark={dark} buy={buy}");
                    }
                }
            }
        }
    }

    #[test]
    fn only_foreign_scripts_ask_for_a_system_font() {
        use super::system_font;
        assert_eq!(system_font('A'), None);
        assert_eq!(system_font('é'), None);
        assert_eq!(system_font('中'), Some("msyh.ttc"));
        assert_eq!(system_font('あ'), Some("msyh.ttc"));
        assert_eq!(system_font('한'), Some("malgun.ttf"));
        assert_eq!(system_font('\u{1F4CB}'), Some("seguisym.ttf"));
    }
}

/// One colour per indicator group, used in the indicator list and the chart legend:
/// purple Momentum, amber Moving averages, teal Structure, rose Volume. The groups kept in
/// the Archive have their own.
pub fn group_colour(group: &str) -> Color32 {
    let (r, g, b) = match group {
        "Momentum" => (156, 106, 222),
        "Moving averages" => (245, 166, 35),
        "Structure" => (38, 166, 154),
        "Volume" => (224, 103, 154),
        "Trend" => (20, 160, 130),
        "Volatility" => (230, 120, 60),
        "Statistics" => (215, 80, 130),
        _ => (128, 128, 128),
    };
    Color32::from_rgb(r, g, b)
}

/// A group colour as text on its own light cover: lighter on dark themes, darker on light.
pub fn group_ink(group: &str, dark: bool) -> Color32 {
    let c = group_colour(group);
    if dark { c.lerp_to_gamma(Color32::WHITE, 0.45) } else { c.lerp_to_gamma(Color32::BLACK, 0.35) }
}
