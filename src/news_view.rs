//! The news list: a tab beside the market watch, and a popup on narrow screens.

use super::*;
use openview::news::{self, Event};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
enum Got {
    #[default]
    Nothing,
    Loading,
    List(Vec<Event>),
    Failed(String),
}

#[derive(Default)]
pub(super) struct News {
    got: Arc<Mutex<Got>>,
    asked: Option<Instant>,
    past: bool,
    small: bool,
    tab: news::Tab,
}

/// The sign that stands for a currency, on its colour.
fn coin(ui: &mut egui::Ui, currency: &str) {
    let (fill, sign) = match currency {
        "USD" => (Color32::from_rgb(46, 125, 90), "$"),
        "EUR" => (Color32::from_rgb(48, 84, 180), "€"),
        "GBP" => (Color32::from_rgb(120, 70, 160), "£"),
        "JPY" => (Color32::from_rgb(188, 60, 70), "¥"),
        "CNY" => (Color32::from_rgb(200, 50, 50), "¥"),
        _ => (Color32::from_rgb(90, 100, 120), "¤"),
    };
    let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 12.0, fill);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, sign, bold(12.0), Color32::WHITE);
}

/// The clock the chart is set to.
fn when(e: &Event) -> String {
    let Some(t) = crate::canvas::local(e.at()) else { return String::new() };
    let format = if e.all_day() { "%a %d %b" } else { "%a %d %b  %H:%M" };
    t.format(format).to_string()
}

fn card(ui: &mut egui::Ui, pal: Palette, e: &Event, tab: news::Tab, now: i64) {
    egui::Frame::new().fill(pal.panel2).corner_radius(14).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            coin(ui, &e.currency);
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
        if let Some((words, moves)) = news::reading_for(e, tab) {
            ui.label(RichText::new(words).size(12.0).color(pal.mute));
            ui.horizontal_wrapped(|ui| {
                for (market, way) in moves {
                    let (arrow, color) = if way > 0 { (icon::ARROW_UP, pal.up) } else { (icon::ARROW_DOWN, pal.down) };
                    home::pill(ui, arrow, market, color, false);
                }
            });
        }
    });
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
        let failed = matches!(self.news.got.lock().as_deref(), Ok(Got::Failed(_)));
        let wait = Duration::from_secs(if failed { 60 } else { 300 });
        if self.news.asked.is_some_and(|t| t.elapsed() < wait) {
            ctx.request_repaint_after(Duration::from_secs(30));
            return;
        }
        self.news.asked = Some(Instant::now());
        if let Ok(mut g) = self.news.got.lock() {
            if !matches!(*g, Got::List(_)) {
                *g = Got::Loading;
            }
        }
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

    pub(super) fn news_list(&mut self, ui: &mut egui::Ui, pal: Palette) {
        self.refresh_news(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            for (tab, name) in news::TABS {
                ui.selectable_value(&mut self.news.tab, tab, name);
            }
        });
        kit::seg(ui, &mut self.news.past, &[(false, "Upcoming"), (true, "Past")]);
        ui.checkbox(&mut self.news.small, "Show small releases");
        how_to_read(ui, pal);
        let got = self.news.got.lock().map(|g| g.clone()).unwrap_or_default();
        let list = match got {
            Got::List(list) => list,
            Got::Failed(e) => {
                ui.label(RichText::new(e).color(pal.down));
                if ui.button(format!("{}  Try again", icon::ARROW_CLOCKWISE)).clicked() {
                    self.news.asked = None;
                }
                return;
            }
            Got::Nothing | Got::Loading => {
                ui.spinner();
                return;
            }
        };
        let now = chrono::Utc::now().timestamp();
        let (past, small, tab) = (self.news.past, self.news.small, self.news.tab);
        let symbol = news::TABS.iter().find(|t| t.0 == tab).map_or("", |t| t.1);
        let mut shown: Vec<&Event> = list.iter().filter(|e| e.kind != "holiday" && (small || e.weight() > 1) && (e.at() < now) == past && tab.lists(e)).collect();
        if past {
            shown.reverse();
        }
        let line = if past { format!("Past news that moved {symbol}") } else { format!("Upcoming news that moves {symbol}") };
        ui.label(RichText::new(line).size(12.0).color(pal.mute));
        egui::ScrollArea::vertical().id_salt(("news", symbol)).auto_shrink([false, true]).show(ui, |ui| {
            if shown.is_empty() {
                ui.label(RichText::new(format!("No {symbol} news for these days.")).color(pal.mute));
            }
            for e in shown.iter().take(80) {
                card(ui, pal, e, tab, now);
            }
            ui.label(RichText::new("Arrows show what usually happens, not what will. Not financial advice. Data: biquote.io").size(12.0).color(pal.mute));
        });
    }

    pub(super) fn news_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let t = motion::presence(ctx, egui::Id::unique("news-t"), self.news_open);
        if t <= 0.0 {
            return;
        }
        let mut open = true;
        dialog(ctx, "News", "news", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            kit::width(ui, 420.0);
            ui.set_min_height((ui.ctx().content_rect().height() - 160.0).min(620.0));
            self.news_list(ui, pal);
        });
        self.news_open &= open;
    }
}
