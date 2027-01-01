//! The news popup: releases for one market, in as many columns as the screen has room for.

use super::*;
use openview::news::{self, Event, Market};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
enum Got {
    #[default]
    Nothing,
    /// Since when.
    Loading(Instant),
    List(Vec<Event>),
    Failed(String),
}

pub(super) struct News {
    got: Arc<Mutex<Got>>,
    asked: Option<Instant>,
    past: bool,
    small: bool,
    market: Market,
    /// The symbol picked by search, shown before the quick picks.
    symbol: Option<Symbol>,
    query: String,
}

impl Default for News {
    fn default() -> Self {
        News { got: Default::default(), asked: None, past: false, small: false, market: Market::Gold, symbol: None, query: String::new() }
    }
}

/// The sign that stands for a currency, on its colour.
fn coin(ui: &mut egui::Ui, currency: &str, size: f32) {
    let (fill, sign) = match currency {
        "USD" => (Color32::from_rgb(46, 125, 90), "$"),
        "EUR" => (Color32::from_rgb(48, 84, 180), "€"),
        "GBP" => (Color32::from_rgb(120, 70, 160), "£"),
        "JPY" => (Color32::from_rgb(188, 60, 70), "¥"),
        "CNY" => (Color32::from_rgb(200, 50, 50), "¥"),
        "AUD" => (Color32::from_rgb(26, 115, 124), "A$"),
        "NZD" => (Color32::from_rgb(40, 110, 90), "N$"),
        "CAD" => (Color32::from_rgb(170, 60, 50), "C$"),
        "CHF" => (Color32::from_rgb(200, 50, 50), "Fr"),
        _ => (Color32::from_rgb(90, 100, 120), "¤"),
    };
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().circle_filled(r.center(), size / 2.0, fill);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, sign, bold(size / 2.0), Color32::WHITE);
}

/// The clock the chart is set to.
fn when(e: &Event) -> String {
    let Some(t) = crate::canvas::local(e.at()) else { return String::new() };
    let format = if e.all_day() { "%a %d %b" } else { "%a %d %b  %H:%M" };
    t.format(format).to_string()
}

fn card(ui: &mut egui::Ui, pal: Palette, e: &Event, market: &Market, now: i64) {
    egui::Frame::new().fill(pal.panel2).corner_radius(14).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            coin(ui, &e.currency, 24.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                crate::theme::need_glyphs(ui.ctx(), &e.name);
                ui.add(egui::Label::new(RichText::new(&e.name).font(bold(13.0))).wrap());
                let mut line = when(e);
                let left = e.at() - now;
                if (0..86_400).contains(&left) && !e.all_day() {
                    line = format!("{line}  ·  in {} h {} m", left / 3600, left % 3600 / 60);
                }
                let weight = ["Small", "Medium", "Big"][usize::from(e.weight()) - 1];
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(weight).font(bold(12.0)).color(if e.weight() == 3 { Color32::from_rgb(245, 158, 11) } else { pal.mute })).on_hover_text("How much it usually moves the market");
                    ui.label(RichText::new(line).size(12.0).color(pal.mute));
                });
            });
        });
        ui.columns(3, |c| {
            for (ui, (name, value)) in c.iter_mut().zip([("Previous", e.previous), ("Forecast", e.forecast), ("Actual", e.actual)]) {
                ui.label(RichText::new(name).size(12.0).color(pal.mute));
                ui.label(RichText::new(e.figure(value)).font(mono(14.0)));
            }
        });
        if let Some((words, moves)) = news::reading_for(e, market) {
            ui.label(RichText::new(words).size(12.0).color(pal.mute));
            ui.horizontal_wrapped(|ui| {
                for (market, way) in moves {
                    let (arrow, color) = if way > 0 { (icon::ARROW_UP, pal.up) } else { (icon::ARROW_DOWN, pal.down) };
                    pill::pill(ui, arrow, &market, color, false);
                }
            });
        }
    });
}

/// How long a feed may take before the waiting is over, whatever became of the asking.
const WAIT: Duration = Duration::from_secs(40);

/// What to do about the news: whether to ask now, and what to show meanwhile.
fn next(got: &Got, asked: Option<Duration>) -> (bool, Option<Got>) {
    match got {
        // Whoever asked never came back.
        Got::Loading(since) if since.elapsed() >= WAIT => (false, Some(Got::Failed("The news feed does not answer.".into()))),
        Got::Loading(_) => (false, None),
        Got::Nothing => (true, Some(Got::Loading(Instant::now()))),
        // The message stays while it tries again, so the wait does not start over on screen.
        Got::Failed(_) => (asked.is_none_or(|t| t >= Duration::from_secs(60)), None),
        Got::List(_) => (asked.is_none_or(|t| t >= Duration::from_secs(300)), None),
    }
}

/// The whole rule on one table, for learning it.
fn how_to_read(ui: &mut egui::Ui, pal: Palette) {
    use news::Kind;
    ui.collapsing(format!("{}  How to read the news", icon::BOOK_OPEN), |ui| {
        ui.label(RichText::new("Compare Actual with Forecast. When Actual is higher, this usually follows. When it is lower, the arrows turn around.").size(12.0));
        egui::Grid::new("how-news").striped(true).spacing([10.0, 4.0]).show(ui, |ui| {
            ui.label("");
            for m in news::MARKETS {
                ui.label(RichText::new(m).font(bold(12.0)));
            }
            ui.end_row();
            for (name, kind) in [("Inflation", Kind::Inflation), ("Jobs added", Kind::Jobs), ("Jobless (bad)", Kind::Jobless), ("Rate", Kind::Rate), ("GDP, sales", Kind::Growth), ("Oil stocks", Kind::OilStocks)] {
                ui.add(egui::Label::new(RichText::new(name).size(12.0)).extend());
                for way in kind.above() {
                    let (mark, color) = match way {
                        1 => (icon::ARROW_UP, pal.up),
                        -1 => (icon::ARROW_DOWN, pal.down),
                        _ => (icon::MINUS, pal.mute),
                    };
                    ui.label(RichText::new(mark).color(color));
                }
                ui.end_row();
            }
        });
        ui.label(RichText::new("A dash means no clear pattern. It is a guide, not a certain call.").size(12.0).color(pal.mute));
    });
}

impl News {
    /// The releases loaded so far.
    pub(super) fn with<T>(&self, read: impl FnOnce(&[Event]) -> T) -> Option<T> {
        match &*self.got.lock().ok()? {
            Got::List(list) => Some(read(list)),
            _ => None,
        }
    }
}

impl App {
    pub(super) fn refresh_news(&mut self, ctx: &egui::Context) {
        ctx.request_repaint_after(Duration::from_secs(5));
        let Ok(mut now) = self.news.got.lock() else { return };
        let (ask, show) = next(&now, self.news.asked.map(|t| t.elapsed()));
        if let Some(show) = show {
            *now = show;
        }
        drop(now);
        if !ask {
            return;
        }
        self.news.asked = Some(Instant::now());
        let (got, ctx) = (self.news.got.clone(), ctx.clone());
        std::thread::spawn(move || {
            let next = match news::fetch() {
                Ok(list) => Got::List(list),
                Err(e) => Got::Failed(e),
            };
            if let Ok(mut g) = got.lock() {
                // A list already on screen stays when a later refresh fails.
                if !matches!((&*g, &next), (Got::List(_), Got::Failed(_))) {
                    *g = next;
                }
            }
            ctx.request_repaint();
        });
    }

    /// Search any symbol, or press a quick pick.
    fn news_picks(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let phone = kit::phone(ui.ctx());
        let mut picked: Option<(Market, Option<Symbol>)> = None;
        let q = self.news.query.trim().to_string();
        let mut found: Vec<Symbol> = Vec::new();
        if !q.is_empty() {
            for src in [Source::Mt5, Source::Binance] {
                let names = self.symbols.get(&src_id(src)).into_iter().flatten();
                found.extend(news::search(names, &q, 8).into_iter().map(|n| Symbol::new(src, n)));
            }
            found.sort_by_key(|s| !s.name.to_uppercase().starts_with(&q.to_uppercase()));
            found.truncate(8);
        }
        let market = |app: &App, s: &Symbol| news::market_of(&s.name, symbols::kind(s, app.path_of(s)) == symbols::Kind::Crypto);
        // An icon and a name, lit when it is the one shown.
        let pick = |ui: &mut egui::Ui, on: bool, name: &str| {
            let b = egui::Button::selectable(on, format!("       {name}")).frame_when_inactive(true).min_size(vec2(0.0, if phone || kit::finger() { 44.0 } else { 30.0 }));
            let res = ui.add(b);
            res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
            res
        };
        ui.horizontal_wrapped(|ui| {
            let wide = if phone { ui.available_width() } else { 180.0 };
            let field = egui::TextEdit::singleline(&mut self.news.query).hint_text(format!("{}  Any symbol", icon::MAGNIFYING_GLASS)).margin(egui::Margin::symmetric(8, if phone || kit::finger() { 13 } else { 6 })).desired_width(wide - 16.0);
            let typed = ui.add(field);
            let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !q.is_empty() {
                for s in &found {
                    let res = pick(ui, false, &s.name);
                    let (hit, rect) = (res.clicked(), res.rect);
                    let path = self.path_of(s).to_string();
                    self.marks.paint(ui.painter(), rect.left_center() + vec2(17.0, 0.0), s, &path);
                    if hit || enter && picked.is_none() {
                        picked = Some((market(self, s), Some(s.clone())));
                    }
                }
                if found.is_empty() {
                    ui.label(RichText::new("No symbol has that name.").color(pal.mute));
                }
                return;
            }
            let mut mark = motion::Choice::new(ui);
            if let Some(s) = self.news.symbol.clone() {
                let own = market(self, &s);
                let res = pick(ui, true, &s.name);
                mark.saw(&res, true);
                let rect = res.rect;
                let path = self.path_of(&s).to_string();
                self.marks.paint(ui.painter(), rect.left_center() + vec2(17.0, 0.0), &s, &path);
                self.news.market = own;
            }
            for (m, name) in news::quick() {
                let on = self.news.symbol.is_none() && self.news.market == m;
                let res = pick(ui, on, name);
                mark.saw(&res, on);
                let (hit, rect) = (res.clicked(), res.rect);
                let at = Rect::from_center_size(rect.left_center() + vec2(17.0, 0.0), vec2(20.0, 20.0));
                let mark = match &m {
                    Market::Gold => Some(Symbol::new(Source::Mt5, "XAUUSD")),
                    Market::Btc => Some(Symbol::new(Source::Binance, "BTCUSDT")),
                    Market::Oil => Some(Symbol::new(Source::Mt5, "USOIL")),
                    _ => None,
                };
                match (mark, &m) {
                    (Some(s), _) => self.marks.paint(ui.painter(), at.center(), &s, ""),
                    (None, Market::Money(c)) => coin(&mut ui.new_child(egui::UiBuilder::new().max_rect(at)), c, 20.0),
                    _ => {}
                }
                if hit {
                    picked = Some((m, None));
                }
            }
            mark.end(ui, "news-market");
        });
        if let Some((market, symbol)) = picked {
            self.news.market = market;
            self.news.symbol = symbol;
            self.news.query.clear();
        }
    }

    fn news_list(&mut self, ui: &mut egui::Ui, pal: Palette, most: usize) {
        self.refresh_news(ui.ctx());
        self.news_picks(ui, pal);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            kit::seg(ui, &mut self.news.past, &[(false, "Upcoming"), (true, "Past")]);
            motion::check(ui, &mut self.news.small, "Show small releases");
        });
        how_to_read(ui, pal);
        let got = self.news.got.lock().map(|g| g.clone()).unwrap_or_default();
        // The releases clear in when they arrive, not with a hard cut.
        let here = motion::presence(ui.ctx(), egui::Id::unique("news-here"), matches!(got, Got::List(_)));
        if matches!(got, Got::List(_)) {
            ui.multiply_opacity(0.3 + 0.7 * here);
        }
        let list = match got {
            Got::List(list) => list,
            Got::Failed(e) => {
                ui.add(egui::Label::new(RichText::new(e).color(pal.down)).wrap());
                ui.label(RichText::new("It tries again by itself every minute.").size(12.0).color(pal.mute));
                if ui.button(format!("{}  Try again", icon::ARROW_CLOCKWISE)).clicked() {
                    self.news.asked = None;
                    if let Ok(mut g) = self.news.got.lock() {
                        *g = Got::Nothing;
                    }
                }
                return;
            }
            Got::Nothing | Got::Loading(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Loading the news").color(pal.mute));
                });
                return;
            }
        };
        let now = chrono::Utc::now().timestamp();
        let (past, small, market) = (self.news.past, self.news.small, self.news.market.clone());
        let name = match &self.news.symbol {
            Some(s) => s.name.clone(),
            None => news::quick().into_iter().find(|q| q.0 == market).map_or_else(String::new, |q| q.1.into()),
        };
        let mut shown: Vec<&Event> = list.iter().filter(|e| e.kind != "holiday" && (small || e.weight() > 1) && (e.at() < now) == past && market.lists(e)).collect();
        if past {
            shown.reverse();
        }
        shown.truncate(80);
        let line = if past { format!("Past news that moved {name}") } else { format!("Upcoming news that moves {name}") };
        ui.label(RichText::new(line).size(12.0).color(pal.mute));
        if shown.is_empty() {
            ui.label(RichText::new(format!("No {name} news for these days.")).color(pal.mute));
        }
        // The line at the end keeps its place under the list.
        let high = kit::rest(ui) - if ui.available_width() < 600.0 { 44.0 } else { 26.0 };
        egui::ScrollArea::vertical().id_salt(("news", &name, past)).max_height(high).min_scrolled_height(high).auto_shrink([false, true]).show(ui, |ui| {
            let nth = news::quick().into_iter().position(|q| q.0 == market).unwrap_or(99);
            motion::page(ui, "news-list", 2 * nth + usize::from(!past), |ui| kit::wall(ui, most.min(shown.len()), shown, |ui, e| card(ui, pal, e, &market, now)));
        });
        ui.add(egui::Label::new(RichText::new("Arrows show what usually happens, not what will. Not financial advice. Data: biquote.io").size(12.0).color(pal.mute)).wrap());
    }

    pub(super) fn news_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(t) = dialog_open(ctx, "news", self.news_open) else { return };
        let mut open = true;
        dialog(ctx, "News", "news", t, &mut open, |ui| {
            // Three columns on a wide screen, one where there is no room beside the chart.
            let columns = if kit::beside(ui.ctx(), "news") { 3 } else { 1 };
            kit::width(ui, if columns == 1 { 420.0 } else { 1130.0 });
            self.news_list(ui, pal, columns);
        });
        self.news_open &= open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_for_news_always_ends() {
        let (ask, show) = next(&Got::Nothing, None);
        assert!(ask && matches!(show, Some(Got::Loading(_))));
        assert!(!next(&Got::Loading(Instant::now()), Some(Duration::ZERO)).0);
        let long = Instant::now().checked_sub(WAIT);
        if let Some(long) = long {
            assert!(matches!(next(&Got::Loading(long), Some(WAIT)), (false, Some(Got::Failed(_)))));
        }
        // A failure is tried again after a minute, and stays readable meanwhile.
        let failed = Got::Failed("no".into());
        assert!(!next(&failed, Some(Duration::from_secs(5))).0);
        assert!(matches!(next(&failed, Some(Duration::from_secs(61))), (true, None)));
        assert!(!next(&Got::List(Vec::new()), Some(Duration::from_secs(61))).0);
    }
}
