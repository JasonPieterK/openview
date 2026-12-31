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

use openview::core::{market, CURRENCIES};

/// Oil or gas, and what it is.
fn energy(name: &str) -> Option<&'static str> {
    match market(name, "").as_deref() {
        Some("USOIL") => Some("US crude oil"),
        Some("UKOIL") => Some("Brent crude oil"),
        Some("NGAS") => Some("Natural gas"),
        _ => None,
    }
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
    let id = market(&s.name, path).unwrap_or_default();
    if ["XAU", "XAG", "XPT", "XPD", "XCU"].iter().any(|m| id.starts_with(m)) || has(&["metal"]) {
        Kind::Metals
    } else if coin_of(&id).is_some() {
        Kind::Crypto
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
        // What the market is decides, not how this broker writes it: gold is one picture as
        // XAUUSD, GOLD.i# or XAUUSDm.
        let k = kind(s, path);
        let id = if s.src == Source::Binance { None } else { market(&s.name, path) };
        let coin = match &id {
            Some(id) => coin_of(id),
            None => (s.src == Source::Binance).then(|| base(&s.name)),
        };
        if let Some((key, bytes)) = coin.and_then(|name| coins::COINS.iter().find(|c| c.0 == name)) {
            let t = self.coins.entry(key).or_insert_with(|| {
                let image = egui::ColorImage::from_rgba_unmultiplied([32, 32], bytes);
                painter.ctx().load_texture(*key, image, egui::TextureOptions::LINEAR)
            });
            let rect = Rect::from_center_size(center, vec2(20.0, 20.0));
            painter.image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            return;
        }
        let rgb = Color32::from_rgb;
        let id = id.unwrap_or_default();
        let disc = |fill: Color32| painter.circle_filled(center, 10.0, fill);
        let word = |text: &str, size: f32| {
            painter.text(center, Align2::CENTER_CENTER, text, bold(size), Color32::WHITE);
        };
        match (k, id.get(..3).unwrap_or("")) {
            (Kind::Metals, "XAU") => bars(painter, center, rgb(88, 62, 8), [rgb(255, 226, 120), rgb(240, 185, 40), rgb(196, 138, 16)]),
            (Kind::Metals, "XAG") => bars(painter, center, rgb(62, 70, 84), [rgb(246, 248, 252), rgb(200, 207, 217), rgb(150, 159, 173)]),
            (Kind::Metals, "XCU") => bars(painter, center, rgb(84, 42, 22), [rgb(250, 190, 150), rgb(214, 132, 84), rgb(166, 90, 50)]),
            (Kind::Metals, _) => bars(painter, center, rgb(52, 66, 76), [rgb(226, 238, 242), rgb(170, 190, 200), rgb(120, 142, 154)]),
            (Kind::Forex, from) => {
                let to = id.get(3..).unwrap_or("");
                // The second currency behind, the first in front, with a thin gap between.
                let gap = painter.ctx().global_style().visuals.panel_fill;
                for (at, name) in [(vec2(3.5, 3.5), to), (vec2(-3.5, -3.5), from)] {
                    let (fill, sign) = money(name);
                    painter.circle_filled(center + at, 7.5, gap);
                    painter.circle_filled(center + at, 6.5, fill);
                    painter.text(center + at, Align2::CENTER_CENTER, sign, bold(if sign.chars().count() > 1 { 6.5 } else { 9.5 }), Color32::WHITE);
                }
            }
            (Kind::Energy, _) => {
                // US oil is black gold, Brent the North Sea's blue, gas a flame.
                match id.as_str() {
                    "NGAS" => {
                        disc(rgb(28, 98, 168));
                        word(icon::FLAME, 13.0);
                    }
                    other => {
                        let (back, ink) = if other == "UKOIL" { (rgb(38, 92, 150), Color32::WHITE) } else { (rgb(226, 170, 60), rgb(28, 26, 30)) };
                        disc(back);
                        painter.add(egui::Shape::convex_polygon(vec![center + vec2(0.0, -6.8), center + vec2(3.5, 0.2), center + vec2(-3.5, 0.2)], ink, Stroke::NONE));
                        painter.circle_filled(center + vec2(0.0, 1.8), 3.9, ink);
                    }
                }
            }
            (Kind::Indices, _) => {
                disc(rgb(60, 100, 190));
                word(k.glyph(), 11.0);
            }
            _ => {
                disc(rgb(80, 96, 140));
                word(&s.name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().to_string(), 10.5);
            }
        }
    }
}

/// The coin in a market such as BTCUSD.
fn coin_of(id: &str) -> Option<&str> {
    let coin = id.strip_suffix("USD")?;
    (!CURRENCIES.contains(&coin) && !["XAU", "XAG", "XPT", "XPD", "XCU"].contains(&coin)).then_some(coin)
}

/// A currency's colour and sign.
fn money(name: &str) -> (Color32, &'static str) {
    let rgb = Color32::from_rgb;
    match name {
        "USD" => (rgb(46, 125, 90), "$"),
        "EUR" => (rgb(48, 84, 180), "\u{20ac}"),
        "GBP" => (rgb(120, 70, 160), "\u{a3}"),
        "JPY" => (rgb(188, 60, 70), "\u{a5}"),
        "CNH" => (rgb(190, 40, 40), "\u{a5}"),
        "CHF" => (rgb(200, 50, 50), "Fr"),
        "AUD" => (rgb(26, 115, 124), "A$"),
        "NZD" => (rgb(40, 110, 90), "N$"),
        "CAD" => (rgb(170, 60, 50), "C$"),
        "SGD" => (rgb(196, 62, 84), "S$"),
        "HKD" => (rgb(176, 52, 96), "H$"),
        "SEK" | "NOK" => (rgb(36, 92, 150), "kr"),
        "IDR" => (rgb(182, 44, 44), "Rp"),
        "ZAR" => (rgb(34, 120, 72), "R"),
        "TRY" => (rgb(200, 44, 52), "TL"),
        "PLN" => (rgb(196, 48, 72), "zl"),
        "MXN" => (rgb(24, 104, 72), "M$"),
        _ => (rgb(90, 100, 120), "\u{a4}"),
    }
}

/// Three cast bars in a pile, on a disc: light on the top face, darker at the front.
fn bars(painter: &egui::Painter, center: egui::Pos2, disc: Color32, [light, front, dark]: [Color32; 3]) {
    painter.circle_filled(center, 10.0, disc);
    let bar = |x: f32, y: f32| {
        let at = |dx: f32, dy: f32| center + vec2(x + dx, y + dy);
        painter.add(egui::Shape::convex_polygon(vec![at(-2.0, -2.1), at(2.0, -2.1), at(3.3, 2.1), at(-3.3, 2.1)], front, Stroke::new(0.6, dark)));
        painter.add(egui::Shape::convex_polygon(vec![at(-2.0, -2.1), at(2.0, -2.1), at(2.4, -0.8), at(-2.4, -0.8)], light, Stroke::NONE));
    };
    bar(-3.5, 3.0);
    bar(3.5, 3.0);
    bar(0.0, -1.8);
}

/// What the picker lists, kept until the search or the lists change.
#[derive(Default)]
pub(super) struct Found {
    print: u64,
    rows: Vec<(Section, Kind, Symbol, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    MarketWatch,
    Source(Source),
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Section::MarketWatch => "Market Watch",
            Section::Source(s) => src_name(s),
        }
    }
}

/// The MetaTrader rows of the watchlist become what its Market Watch holds; those still there
/// keep the person's order, new ones follow.
fn mirror(watch: &mut Vec<Symbol>, market: &[String]) {
    watch.retain(|s| s.src != Source::Mt5 || market.contains(&s.name));
    let known: std::collections::HashSet<String> = watch.iter().filter(|s| s.src == Source::Mt5).map(|s| s.name.clone()).collect();
    watch.extend(market.iter().filter(|n| !known.contains(*n)).map(|n| Symbol::new(Source::Mt5, n)));
}

/// The symbol a chart should show in place of `name`: when this broker does not have it, or keeps
/// it without prices while another variant of the same market is live.
fn replacement(name: &str, path: &str, offers: &[openview::core::Offer]) -> Option<String> {
    let here = offers.iter().find(|o| o.name == name);
    if here.is_some_and(|o| o.live != Some(false)) {
        return None;
    }
    let other = openview::core::best(&market(name, path)?, offers).filter(|n| *n != name)?;
    let live = offers.iter().find(|o| o.name == other)?.live;
    (here.is_none() || live == Some(true)).then(|| other.to_string())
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
        let listed = |v: &Vec<String>| v.contains(&s.name);
        match s.src {
            // Before the list arrives nothing is known to be wrong.
            Source::Binance => self.symbols.get(&src_id(s.src)).is_none_or(listed),
            Source::Mt5 => self.quotes.contains_key(s) || self.trade.specs.contains_key(&s.name),
        }
    }

    pub(super) fn symbol_window(&mut self, ctx: &egui::Context, pal: Palette) {
        if let Some(mode) = &self.picking {
            self.picking_last = match mode {
                Picking::Main => "Choose symbol",
                Picking::Watch => "Add to market watch",
                Picking::Compare => "Compare with",
            };
        }
        let Some(t) = dialog_open(ctx, "symbols", self.picking.is_some()) else {
            self.found = Default::default();
            return;
        };
        let mut open = true;
        let mut chosen = None;
        let q = self.query.to_uppercase();
        self.find(&q);
        let found = std::mem::take(&mut self.found);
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
                let mut mark = motion::Choice::new(ui);
                ui.spacing_mut().button_padding = vec2(10.0, 5.0);
                if crate::kit::phone(ui.ctx()) {
                    ui.spacing_mut().interact_size.y = 44.0;
                }
                mark.value(ui, &mut tab, None, format!("{}  All", icon::LIST));
                for k in Kind::ALL {
                    mark.value(ui, &mut tab, Some(k), format!("{}  {}", k.glyph(), k.name()));
                }
                mark.end(ui, "symbol-kind");
            };
            if short {
                egui::ScrollArea::horizontal().id_salt("kinds").show(ui, |ui| ui.horizontal(|ui| chips(ui)));
            } else {
                ui.horizontal_wrapped(chips);
            }
            ui.separator();
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                motion::jump(ui.ctx());
                chosen = found.rows.iter().find(|x| x.2.name.eq_ignore_ascii_case(&q)).or(found.rows.first()).map(|x| x.2.clone());
            }
            let high = if short { (ui.ctx().content_rect().height() - 220.0).max(100.0) } else { 430.0 };
            let nth = self.kind_tab.and_then(|k| Kind::ALL.iter().position(|a| *a == k)).map_or(0, |k| k + 1);
            egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high.min(360.0)).auto_shrink([false, false]).show_viewport(ui, |ui, view| {
                let turn = motion::Page::start(ui, "symbol-list", nth);
                // Brokers list thousands: only the rows in sight are drawn.
                const ROW: f32 = 46.0;
                const HEAD: f32 = 26.0;
                let heads = found.rows.windows(2).filter(|w| w[0].0 != w[1].0).count() + usize::from(!found.rows.is_empty());
                let (left, top, wide) = (ui.max_rect().left(), ui.max_rect().top(), ui.available_width());
                if !found.rows.is_empty() {
                    ui.set_height(found.rows.len() as f32 * ROW + heads as f32 * HEAD);
                }
                let (mut y, mut section) = (0.0, None);
                for (at, k, s, desc) in &found.rows {
                    if section != Some(*at) {
                        section = Some(*at);
                        ui.painter().text(pos2(left + 2.0, top + y + HEAD / 2.0), Align2::LEFT_CENTER, at.title(), bold(12.0), pal.mute);
                        y += HEAD;
                    }
                    let from = y;
                    y += ROW;
                    if y < view.min.y || from > view.max.y {
                        continue;
                    }
                    theme::need_glyphs(ctx, &s.name);
                    theme::need_glyphs(ctx, desc);
                    let rect = Rect::from_min_size(pos2(left, top + from), vec2(wide, ROW - 2.0));
                    let res = ui.interact(rect, ui.scope_id().with(("symbol", s)), Sense::click());
                    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {desc}, {}", s.name, src_name(s.src))));
                    let spec = self.trade.specs.get(&s.name).filter(|_| s.src == Source::Mt5);
                    let path = spec.map_or("", |x| x.path.as_str()).to_string();
                    // Why a chart of it would stand still, or an order would be refused.
                    let note = match spec {
                        Some(x) if x.live == Some(false) => "No live prices",
                        Some(x) if x.quote_only => "View only",
                        _ => k.name(),
                    };
                    let lift = motion::hover(&res);
                    let p = ui.painter();
                    if lift > 0.0 {
                        p.rect_filled(rect, 4.0, pal.panel2.gamma_multiply(lift));
                    }
                    self.marks.paint(p, rect.left_center() + vec2(18.0, 0.0), s, &path);
                    p.text(rect.left_center() + vec2(40.0, -8.0), Align2::LEFT_CENTER, &s.name, bold(13.5), pal.ink);
                    let mut job = egui::text::LayoutJob::simple_singleline(desc.clone(), theme::ui_font(12.0), pal.mute);
                    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 160.0).max(60.0));
                    let words = p.layout_job(job);
                    p.galley(rect.left_center() + vec2(40.0, 9.0 - words.size().y / 2.0), words, pal.mute);
                    p.text(rect.right_center() + vec2(-10.0, -8.0), Align2::RIGHT_CENTER, src_name(s.src), theme::ui_font(12.0), pal.ink);
                    p.text(rect.right_center() + vec2(-10.0, 9.0), Align2::RIGHT_CENTER, note, theme::ui_font(12.0), pal.mute);
                    if res.clicked() {
                        chosen = Some(s.clone());
                    }
                }
                if found.rows.is_empty() {
                    let waiting = self.symbols.is_empty();
                    ui.label(if waiting { "Waiting for the symbol lists. Check the status at the bottom." } else { "No match. MetaTrader symbols appear once MetaTrader 5 is open and logged in." });
                }
                turn.end(ui);
            });
        });
        self.found = found;
        self.kind_tab = tab;
        if let Some(s) = chosen {
            match self.picking {
                Some(Picking::Watch) => {
                    if s.src == Source::Mt5 {
                        self.feeds.select(&s.name, true);
                    }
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

    /// Every symbol that fits the search: MetaTrader's Market Watch first, then all the broker
    /// has, then the exchange's.
    fn find(&mut self, q: &str) {
        let print = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (q, self.kind_tab.map(|k| k as u8), self.lists, &self.state.watch).hash(&mut h);
            h.finish() | 1
        };
        if self.found.print == print {
            return;
        }
        if self.found.print == 0 {
            // Just opened: a symbol added in the terminal a moment ago should be here.
            self.feeds.read_symbols();
        }
        let mut rows = Vec::new();
        for src in [Source::Mt5, Source::Binance] {
            let names = self.symbols.get(&src_id(src)).map_or(&[][..], Vec::as_slice);
            let listed: std::collections::HashSet<&str> = names.iter().map(String::as_str).collect();
            let first: Vec<&String> = self.state.watch.iter().filter(|s| s.src == src && listed.contains(s.name.as_str())).map(|s| &s.name).collect();
            let taken: std::collections::HashSet<&str> = first.iter().map(|n| n.as_str()).collect();
            let mut mine = Vec::new();
            for (n, watched) in first.iter().map(|n| (*n, true)).chain(names.iter().filter(|n| !taken.contains(n.as_str())).map(|n| (n, false))) {
                let s = Symbol::new(src, n);
                let path = self.path_of(&s);
                let k = kind(&s, path);
                if self.kind_tab.is_some_and(|want| want != k) {
                    continue;
                }
                let desc = match self.trade.specs.get(n).filter(|x| src == Source::Mt5 && !x.desc.is_empty()) {
                    Some(spec) => spec.desc.clone(),
                    None => describe(&s),
                };
                let name = n.to_uppercase();
                // "gold" also finds XAUUSD, whatever the broker says about it.
                let other = q.len() > 2 && market(&s.name, path).is_some_and(|id| id.contains(q) || market(q, "").as_ref() == Some(&id));
                if !(q.is_empty() || name.contains(q) || desc.to_uppercase().contains(q) || other) {
                    continue;
                }
                let section = if src == Source::Mt5 && watched { Section::MarketWatch } else { Section::Source(src) };
                mine.push((!name.starts_with(q), (section, k, s, desc)));
            }
            if !q.is_empty() {
                // Within a section, names that begin with what was typed come first.
                mine.sort_by_key(|(late, row)| (row.0 != Section::MarketWatch, *late));
            }
            rows.extend(mine.into_iter().map(|m| m.1));
        }
        self.found = Found { print, rows };
    }

    /// A list of symbols came in.
    pub(super) fn listed(&mut self) {
        self.lists += 1;
        let names = self.symbols.get(&src_id(Source::Mt5)).map_or(&[][..], Vec::as_slice);
        // The demo and the phone know only names.
        let offers: Vec<_> = if self.trade.specs.is_empty() { names.iter().map(|n| openview::core::Offer { name: n, ..Default::default() }).collect() } else { self.trade.specs.values().map(|s| s.offer()).collect() };
        self.top = openview::core::locked(&offers, true);
    }

    /// The broker's symbols: the watchlist follows MetaTrader's Market Watch, and a chart of a
    /// symbol without prices here moves to the live one of the same market.
    pub(super) fn specs(&mut self, list: Vec<openview::mt5::Spec>) {
        let market: Vec<String> = list.iter().filter(|s| s.watch).map(|s| s.name.clone()).collect();
        if !market.is_empty() {
            mirror(&mut self.state.watch, &market);
        }
        let offers: Vec<_> = list.iter().map(|s| s.offer()).collect();
        // Only at first: later on, a chart of a quiet symbol was opened on purpose.
        let early = self.account_at.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(60);
        let mut told = None;
        for (i, p) in self.state.layout.panes.iter_mut().enumerate() {
            if p.symbol.src != Source::Mt5 || offers.is_empty() {
                continue;
            }
            let here = offers.iter().any(|o| o.name == p.symbol.name);
            let path = self.trade.specs.get(&p.symbol.name).map_or("", |s| s.path.as_str());
            let Some(name) = replacement(&p.symbol.name, path, &offers).filter(|_| early || !here) else { continue };
            told = Some(if here { format!("{} has no live prices here. Showing {name}.", p.symbol.name) } else { format!("This account has no {}. Showing {name}.", p.symbol.name) });
            p.symbol = Symbol::new(Source::Mt5, &name);
            if let Some(v) = self.views.get_mut(i) {
                v.reset();
            }
        }
        if let Some(text) = told {
            self.toast = Some((text, Instant::now()));
        }
        self.trade.specs = list.into_iter().map(|s| (s.name.clone(), s)).collect();
        self.needed.clear();
        self.listed();
    }

    /// Another account is in the terminal: what is on screen from the old one goes at once.
    pub(super) fn switched(&mut self, src: Source) {
        self.bars.retain(|k, _| k.0.src != src);
        self.nodata.retain(|k, _| k.0.src != src);
        self.loading.retain(|k, _| k.0.src != src);
        self.depth.retain(|k, _| k.0.src != src);
        self.quotes.retain(|s, _| s.src != src);
        self.books.retain(|s, _| s.src != src);
        self.ticks.retain(|s, _| s.src != src);
        self.first_quote.retain(|s, _| s.src != src);
        self.symbols.remove(&src_id(src));
        self.trade.specs.clear();
        self.trade.values.clear();
        self.trade.positions.clear();
        self.trade.resting.clear();
        self.trade.deals.clear();
        self.trade.account = None;
        // A box opened for the old account must never send on the new one.
        self.trade.close(true, true, true, true, true);
        self.trade.ask_one_click = false;
        self.trade.sheet = false;
        // The new account's past stops are no news.
        self.last_deal = None;
        self.account_at = None;
        self.listed();
        self.views.iter_mut().for_each(|v| v.dirty = true);
        self.toast = Some(("MetaTrader 5 changed account. Loading its symbols and trades.".into(), Instant::now()));
    }

    /// MetaTrader sends prices only for what is in its Market Watch, so what an alert, the phone
    /// or the top of the watchlist needs is put there.
    pub(super) fn keep_watched(&mut self, charts: &[Key]) {
        if self.trade.specs.is_empty() || self.dark(Source::Mt5) {
            return;
        }
        let phone = self.account.iter().flat_map(|a| &a.wanted.watch);
        let alerts = self.state.alerts.iter().filter(|a| !a.fired).map(|a| &a.symbol);
        let mut needed: Vec<String> = self.top.iter().chain(alerts).chain(phone).chain(charts.iter().map(|k| &k.0)).filter(|s| s.src == Source::Mt5).map(|s| s.name.clone()).collect();
        needed.sort_unstable();
        needed.dedup();
        if needed == self.needed {
            return;
        }
        for n in &needed {
            if self.trade.specs.get(n).is_some_and(|s| !s.watch) {
                self.feeds.select(n, true);
            }
        }
        self.needed = needed;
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
    fn a_market_is_the_same_under_every_name() {
        let m = |n: &str| Symbol::new(Source::Mt5, n);
        for n in ["XAUUSD", "XAUUSD.sc", "GOLD.i#", "SILVERm"] {
            assert_eq!(kind(&m(n), r"Spot\Any"), Kind::Metals, "{n}");
        }
        for n in ["BTCUSD#", "BTCUSD", "ETHUSDm"] {
            assert_eq!(kind(&m(n), ""), Kind::Crypto, "{n}");
        }
        assert_eq!(kind(&m("GOLD"), r"Stocks\US\GOLD"), Kind::Stocks);
        assert_eq!((coin_of("BTCUSD"), coin_of("EURUSD"), coin_of("XAUUSD")), (Some("BTC"), None, None));
    }

    #[test]
    fn the_watchlist_follows_market_watch() {
        let (m, b) = (|n: &str| Symbol::new(Source::Mt5, n), |n: &str| Symbol::new(Source::Binance, n));
        let mut watch = vec![b("BTCUSDT"), m("USDJPY"), m("OLD"), b("ETHUSDT"), m("EURUSD")];
        mirror(&mut watch, &["EURUSD", "GOLD.i#", "USDJPY"].map(String::from));
        assert_eq!(watch, [b("BTCUSDT"), m("USDJPY"), b("ETHUSDT"), m("EURUSD"), m("GOLD.i#")]);
    }

    #[test]
    fn a_dead_chart_moves_to_the_live_variant() {
        let o = |name, live| openview::core::Offer { name, live, ..Default::default() };
        let list = [o("XAUUSD.sc", Some(false)), o("GOLD.i#", Some(true)), o("EURUSD", Some(true)), o("US500", None)];
        assert_eq!(replacement("XAUUSD.sc", "", &list).as_deref(), Some("GOLD.i#"));
        assert_eq!(replacement("XAUUSD", "", &list).as_deref(), Some("GOLD.i#"), "the last account's name");
        assert_eq!(replacement("EURUSDm", "", &list).as_deref(), Some("EURUSD"));
        assert_eq!(replacement("EURUSD", "", &list), None);
        assert_eq!(replacement("US500", "", &list), None, "nothing known against it");
        assert_eq!(replacement("GBPUSD", "", &list), None, "nothing to move to");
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
