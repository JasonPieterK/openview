//! The symbol picker and the little marks beside symbol names.

use super::*;

#[path = "../assets/coins/mod.rs"]
mod coins;

/// What a market is, for the picker's tabs.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub(super) enum Kind {
    Crypto,
    Forex,
    Metals,
    Indices,
    Energy,
    Stocks,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 7] = [Kind::Crypto, Kind::Forex, Kind::Metals, Kind::Indices, Kind::Energy, Kind::Stocks, Kind::Other];
    pub fn name(self) -> &'static str {
        match self {
            Kind::Crypto => "Crypto",
            Kind::Forex => "Forex",
            Kind::Metals => "Metals",
            Kind::Indices => "Indices",
            Kind::Energy => "Energy",
            Kind::Stocks => "Stocks",
            Kind::Other => "Other",
        }
    }
    fn glyph(self) -> &'static str {
        match self {
            Kind::Crypto => icon::CURRENCY_BTC,
            Kind::Forex => icon::CURRENCY_CIRCLE_DOLLAR,
            Kind::Metals => icon::COINS,
            Kind::Indices => icon::CHART_LINE,
            Kind::Energy => icon::DROP,
            Kind::Stocks => icon::BUILDINGS,
            Kind::Other => icon::SQUARES_FOUR,
        }
    }
}

const CURRENCIES: [&str; 14] = ["USD", "EUR", "GBP", "JPY", "CHF", "AUD", "NZD", "CAD", "SEK", "NOK", "SGD", "HKD", "CNH", "IDR"];

/// Oil and gas names, with what each one is. Brokers add their own suffixes.
const ENERGY: [(&str, &str); 12] = [
    ("USOIL", "US crude oil"),
    ("OILCASH", "US crude oil"),
    ("XTIUSD", "US crude oil"),
    ("WTI", "US crude oil"),
    ("USCRUDE", "US crude oil"),
    ("UKOIL", "Brent crude oil"),
    ("XBRUSD", "Brent crude oil"),
    ("BRENT", "Brent crude oil"),
    ("UKCRUDE", "Brent crude oil"),
    ("XNGUSD", "Natural gas"),
    ("NGAS", "Natural gas"),
    ("NATGAS", "Natural gas"),
];

fn energy(name: &str) -> Option<&'static str> {
    let n = name.to_uppercase();
    ENERGY.iter().find(|e| n.starts_with(e.0)).map(|e| e.1)
}

/// The line under a symbol when the broker gives none.
pub(super) fn describe(s: &Symbol) -> String {
    let n = s.name.as_str();
    if s.src == Source::Binance {
        let b = base(n);
        return if b.len() < n.len() { format!("{b} / {}", &n[b.len()..]) } else { n.to_string() };
    }
    if let Some(what) = energy(n) {
        return what.to_string();
    }
    let money = |c: &str| CURRENCIES.contains(&c) || c == "XAU" || c == "XAG";
    match (n.get(..3), n.get(3..)) {
        (Some(a), Some(b)) if money(a) && money(b) => format!("{a} / {b}"),
        _ => n.to_string(),
    }
}

/// From the broker's folder first, then from the name.
pub(super) fn kind(s: &Symbol, path: &str) -> Kind {
    if s.src == Source::Binance {
        return Kind::Crypto;
    }
    let (p, n) = (path.to_lowercase(), s.name.to_uppercase());
    let has = |words: &[&str]| words.iter().any(|w| p.contains(w));
    if n.starts_with("XAU") || n.starts_with("XAG") || has(&["metal"]) {
        Kind::Metals
    } else if has(&["crypto"]) {
        Kind::Crypto
    } else if has(&["indic", "index"]) {
        Kind::Indices
    } else if has(&["energ", "oil"]) || (energy(&n).is_some() && !has(&["stock", "share", "equit"])) {
        Kind::Energy
    } else if has(&["stock", "share", "equit"]) {
        Kind::Stocks
    } else if has(&["forex", "fx"]) || (n.len() >= 6 && n.is_char_boundary(6) && CURRENCIES.contains(&&n[..3]) && CURRENCIES.contains(&&n[3..6])) {
        Kind::Forex
    } else {
        Kind::Other
    }
}

/// The coin in a Binance pair, such as BTC in BTCUSDT.
fn base(name: &str) -> &str {
    ["FDUSD", "USDT", "USDC", "TUSD", "BTC", "ETH", "BNB", "EUR", "TRY", "USD"].iter().find_map(|q| name.strip_suffix(q).filter(|b| !b.is_empty())).unwrap_or(name)
}

#[derive(Default)]
pub(super) struct Marks {
    coins: HashMap<&'static str, egui::TextureHandle>,
}

impl Marks {
    /// The mark as a widget, for rows built from labels.
    pub fn inline(&mut self, ui: &mut egui::Ui, s: &Symbol, path: &str) {
        let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
        self.paint(ui.painter(), r.center(), s, path);
    }

    /// The mark for a MetaTrader symbol known only by name.
    pub fn mt5(&mut self, ui: &mut egui::Ui, specs: &HashMap<String, openview::mt5::Spec>, name: &str) {
        self.inline(ui, &Symbol::new(Source::Mt5, name), specs.get(name).map_or("", |x| x.path.as_str()));
    }

    /// A round mark: the coin's own logo, the currency's sign, or the market's icon.
    pub fn paint(&mut self, painter: &egui::Painter, center: egui::Pos2, s: &Symbol, path: &str) {
        let k = kind(s, path);
        if s.src == Source::Binance || k == Kind::Crypto {
            let name = base(&s.name);
            if let Some((key, bytes)) = coins::COINS.iter().find(|c| c.0 == name) {
                let t = self.coins.entry(key).or_insert_with(|| {
                    let image = egui::ColorImage::from_rgba_unmultiplied([32, 32], bytes);
                    painter.ctx().load_texture(*key, image, egui::TextureOptions::LINEAR)
                });
                let rect = Rect::from_center_size(center, vec2(20.0, 20.0));
                painter.image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                return;
            }
        }
        let rgb = Color32::from_rgb;
        let name = s.name.to_uppercase();
        let (fill, mark): (Color32, String) = match k {
            Kind::Forex => {
                let sign = |c: &str| match c {
                    "USD" => (rgb(46, 125, 90), "$"),
                    "EUR" => (rgb(48, 84, 180), "€"),
                    "GBP" => (rgb(120, 70, 160), "£"),
                    "JPY" => (rgb(188, 60, 70), "¥"),
                    "CHF" => (rgb(200, 50, 50), "Fr"),
                    "AUD" => (rgb(26, 115, 124), "A$"),
                    "NZD" => (rgb(40, 110, 90), "N$"),
                    "CAD" => (rgb(170, 60, 50), "C$"),
                    _ => (rgb(90, 100, 120), "¤"),
                };
                let (fill, mark) = sign(name.get(..3).unwrap_or(""));
                (fill, mark.into())
            }
            Kind::Metals => {
                if name.starts_with("XAG") {
                    (rgb(98, 107, 122), "Ag".into())
                } else if name.starts_with("XAU") {
                    (rgb(143, 100, 8), "Au".into())
                } else {
                    (rgb(150, 110, 80), k.glyph().into())
                }
            }
            Kind::Stocks | Kind::Crypto | Kind::Other => (rgb(80, 96, 140), name.chars().take(1).collect()),
            Kind::Indices => (rgb(60, 100, 190), k.glyph().into()),
            Kind::Energy => (rgb(70, 70, 80), k.glyph().into()),
        };
        painter.circle_filled(center, 10.0, fill);
        painter.text(center, Align2::CENTER_CENTER, mark, bold(10.5), Color32::WHITE);
    }
}

impl App {
    pub(super) fn path_of(&self, s: &Symbol) -> &str {
        if s.src == Source::Mt5 {
            self.trade.specs.get(&s.name).map_or("", |x| x.path.as_str())
        } else {
            ""
        }
    }

    /// Whether this symbol can be shown now. MetaTrader ones need the broker.
    pub(super) fn available(&self, s: &Symbol) -> bool {
        let listed = |v: &Vec<String>| v.iter().any(|n| *n == s.name);
        match s.src {
            // Before the list arrives nothing is known to be wrong.
            Source::Binance => self.symbols.get(&src_id(s.src)).is_none_or(listed),
            Source::Mt5 => self.quotes.contains_key(s) || self.trade.specs.contains_key(&s.name),
        }
    }

    pub(super) fn symbol_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let t = motion::presence(ctx, egui::Id::unique("symbols-t"), self.picking.is_some());
        if let Some(mode) = &self.picking {
            self.picking_last = match mode {
                Picking::Main => "Choose symbol",
                Picking::Watch => "Add to market watch",
                Picking::Compare => "Compare with",
            };
        }
        if t <= 0.0 {
            return;
        }
        let mut open = true;
        let mut chosen = None;
        let q = self.query.to_uppercase();
        // Every symbol that works right now, with what it is.
        let mut found: Vec<(Kind, Symbol, String)> = Vec::new();
        for src in [Source::Mt5, Source::Binance] {
            let names = self.symbols.get(&src_id(src)).cloned().unwrap_or_default();
            // Gold, the big coins and the watchlist come first while nothing is typed.
            let first: Vec<&String> = self.state.watch.iter().filter(|s| s.src == src).filter_map(|s| names.iter().find(|n| **n == s.name)).collect();
            let rest = names.iter().filter(|n| !first.contains(n));
            let mut taken = 0;
            for n in first.iter().copied().chain(rest) {
                let s = Symbol::new(src, n);
                let path = self.path_of(&s);
                let k = kind(&s, path);
                let desc = match self.trade.specs.get(n).filter(|x| src == Source::Mt5 && !x.desc.is_empty()) {
                    Some(spec) => spec.desc.clone(),
                    None => describe(&s),
                };
                if (self.kind_tab.is_some_and(|want| want != k)) || !(q.is_empty() || n.to_uppercase().contains(&q) || desc.to_uppercase().contains(&q)) {
                    continue;
                }
                theme::need_glyphs(ctx, &s.name);
                theme::need_glyphs(ctx, &desc);
                found.push((k, s, desc));
                taken += 1;
                if taken >= 80 {
                    break;
                }
            }
        }
        let title = self.picking_last;
        let mut tab = self.kind_tab;
        dialog(ctx, title, "symbols", t, Align2::CENTER_TOP, 70.0, &mut open, |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 40.0).min(540.0));
            let res = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text(format!("{}  Search, e.g. BTC, gold or EURUSD", icon::MAGNIFYING_GLASS)).desired_width(f32::INFINITY));
            if self.picking.is_some() {
                res.request_focus();
            }
            ui.add_space(4.0);
            // A low screen keeps the chips on one row that slides, so that the list has room.
            let short = crate::kit::short(ui.ctx());
            let mut chips = |ui: &mut egui::Ui| {
                // Rounded chips, as TradingView's.
                let widgets = &mut ui.visuals_mut().widgets;
                for w in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
                    w.corner_radius = 14.into();
                }
                ui.visuals_mut().selection.bg_fill = pal.ink;
                ui.visuals_mut().selection.stroke.color = pal.panel;
                ui.spacing_mut().button_padding = vec2(10.0, 5.0);
                if crate::kit::phone(ui.ctx()) {
                    ui.spacing_mut().interact_size.y = 44.0;
                }
                ui.selectable_value(&mut tab, None, format!("{}  All", icon::LIST));
                for k in Kind::ALL {
                    ui.selectable_value(&mut tab, Some(k), format!("{}  {}", k.glyph(), k.name()));
                }
            };
            if short {
                egui::ScrollArea::horizontal().id_salt("kinds").show(ui, |ui| ui.horizontal(|ui| chips(ui)));
            } else {
                ui.horizontal_wrapped(chips);
            }
            ui.separator();
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                chosen = found.iter().find(|x| x.1.name.eq_ignore_ascii_case(&q)).or(found.first()).map(|x| x.1.clone());
            }
            let high = if short { (ui.ctx().content_rect().height() - 220.0).max(100.0) } else { 430.0 };
            egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high.min(360.0)).auto_shrink([false, false]).show(ui, |ui| {
                let mut provider = None;
                for (k, s, desc) in &found {
                    if provider != Some(s.src) {
                        provider = Some(s.src);
                        ui.add_space(4.0);
                        ui.label(RichText::new(src_name(s.src)).font(bold(12.0)).color(pal.mute));
                    }
                    let (rect, res) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {desc}, {}", s.name, src_name(s.src))));
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let path = self.path_of(s).to_string();
                    let p = ui.painter();
                    if res.hovered() {
                        p.rect_filled(rect, 4.0, pal.panel2);
                    }
                    self.marks.paint(p, rect.left_center() + vec2(18.0, 0.0), s, &path);
                    p.text(rect.left_center() + vec2(40.0, -8.0), Align2::LEFT_CENTER, &s.name, bold(13.5), pal.ink);
                    let mut job = egui::text::LayoutJob::simple_singleline(desc.clone(), theme::ui_font(12.0), pal.mute);
                    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 160.0).max(60.0));
                    let words = p.layout_job(job);
                    p.galley(rect.left_center() + vec2(40.0, 9.0 - words.size().y / 2.0), words, pal.mute);
                    p.text(rect.right_center() + vec2(-10.0, -8.0), Align2::RIGHT_CENTER, src_name(s.src), theme::ui_font(12.0), pal.ink);
                    p.text(rect.right_center() + vec2(-10.0, 9.0), Align2::RIGHT_CENTER, k.name(), theme::ui_font(12.0), pal.mute);
                    if res.clicked() {
                        chosen = Some(s.clone());
                    }
                }
                if found.is_empty() {
                    let waiting = self.symbols.is_empty();
                    ui.label(if waiting { "Waiting for the symbol lists. Check the status at the bottom." } else { "No match. MetaTrader symbols appear once MetaTrader 5 is open and logged in." });
                }
            });
        });
        self.kind_tab = tab;
        if let Some(s) = chosen {
            match self.picking {
                Some(Picking::Watch) => {
                    if !self.state.watch.contains(&s) {
                        self.state.watch.push(s);
                    }
                }
                Some(Picking::Compare) => self.state.layout.panes[self.active].compare = Some(s),
                _ => self.set_symbol(s),
            }
            open = false;
        }
        if !open {
            self.picking = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markets_are_grouped() {
        let m = |n: &str| Symbol::new(Source::Mt5, n);
        assert_eq!(kind(&m("XAUUSD"), r"Forex\XAUUSD"), Kind::Metals);
        assert_eq!(kind(&m("EURUSDm"), ""), Kind::Forex);
        assert_eq!(kind(&m("US30"), r"Indices\US30"), Kind::Indices);
        assert_eq!(kind(&m("AAPL"), r"Stocks\US\AAPL"), Kind::Stocks);
        assert_eq!(kind(&m("é€"), ""), Kind::Other);
        assert_eq!(base("BTCUSDT"), "BTC");
        assert_eq!(base("ETHBTC"), "ETH");
    }

    #[test]
    fn descriptions_and_energy() {
        let m = |n: &str| Symbol::new(Source::Mt5, n);
        assert_eq!(describe(&m("USDJPY")), "USD / JPY");
        assert_eq!(describe(&m("XAUUSD")), "XAU / USD");
        assert_eq!(describe(&m("US500.cash#")), "US500.cash#");
        assert_eq!(describe(&m("USOIL")), "US crude oil");
        assert_eq!(describe(&Symbol::new(Source::Binance, "BTCUSDT")), "BTC / USDT");
        for n in ["USOIL", "UKOIL", "XTIUSD", "XBRUSD", "NGAS", "USOILm"] {
            assert_eq!(kind(&m(n), ""), Kind::Energy, "{n}");
        }
    }
}
