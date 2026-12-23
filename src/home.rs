//! The dashboard: your markets at a glance, one press from the chart.

use super::*;

/// Timeframe of the little price lines (1 hour).
pub(super) const SPARK_TF: usize = 5;

impl App {
    /// Symbols the dashboard draws, so that their history is asked for.
    pub(super) fn home_symbols(&self) -> Vec<Symbol> {
        self.state.watch.iter().filter(|s| self.available(s)).take(16).cloned().collect()
    }

    pub(super) fn home_page(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let mut open = None;
        let mut layout = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}  Home", icon::HOUSE)).font(bold(22.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(format!("{}  Back to chart", icon::CHART_LINE)).clicked() {
                        self.home = false;
                    }
                });
            });
            ui.add_space(6.0);
            // Account and connections.
            ui.horizontal_wrapped(|ui| {
                let chip = |ui: &mut egui::Ui, text: String, color: Color32| {
                    egui::Frame::new().fill(pal.panel2).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| ui.label(RichText::new(text).color(color)));
                };
                match &self.trade.account {
                    Some(a) => {
                        chip(ui, format!("{}  {} account {}", icon::WALLET, if a.demo { "Demo" } else { "REAL" }, a.login), if a.demo { pal.ink } else { pal.down });
                        chip(ui, format!("Balance {:.2} {}", a.balance, a.currency), pal.ink);
                        chip(ui, format!("Equity {:.2}", a.equity), pal.ink);
                        chip(ui, format!("Open {:+.2} on {}", a.profit, self.trade.positions.len()), if a.profit >= 0.0 { pal.up } else { pal.down });
                        chip(ui, format!("Closed today {:+.2}", a.day_closed), if a.day_closed >= 0.0 { pal.up } else { pal.down });
                    }
                    None if !cfg!(target_os = "android") => chip(ui, format!("{}  Open MetaTrader 5 and log in to see your account here", icon::PLUGS), pal.mute),
                    None => {}
                }
            });
            ui.add_space(12.0);
            ui.label(RichText::new(format!("{}  Watchlist", icon::STAR)).font(bold(14.0)));
            let symbols = self.home_symbols();
            ui.horizontal_wrapped(|ui| {
                for s in &symbols {
                    let (rect, res) = ui.allocate_exact_size(vec2(220.0, 112.0), Sense::click());
                    let path = self.path_of(s).to_string();
                    let lift = motion::presence(ui.ctx(), res.id, res.hovered());
                    let p = ui.painter();
                    p.rect_filled(rect.translate(vec2(0.0, -2.0 * lift)), 8.0, pal.panel2);
                    let rect = rect.translate(vec2(0.0, -2.0 * lift));
                    self.marks.paint(p, rect.left_top() + vec2(20.0, 20.0), s, &path);
                    p.text(rect.left_top() + vec2(38.0, 20.0), Align2::LEFT_CENTER, &s.name, bold(13.5), pal.ink);
                    if let Some(&(last, change)) = self.quotes.get(s) {
                        let color = if change >= 0.0 { pal.up } else { pal.down };
                        p.text(rect.left_top() + vec2(12.0, 46.0), Align2::LEFT_CENTER, price(last), mono(14.0), pal.ink);
                        p.text(rect.right_top() + vec2(-12.0, 46.0), Align2::RIGHT_CENTER, format!("{change:+.2}%"), mono(12.0), color);
                    } else {
                        p.text(rect.left_top() + vec2(12.0, 46.0), Align2::LEFT_CENTER, "no data yet", theme::ui_font(12.0), pal.mute);
                    }
                    if let Some(bars) = self.bars.get(&(s.clone(), SPARK_TF)).filter(|b| b.len() > 1) {
                        let last = &bars[bars.len().saturating_sub(48)..];
                        let (lo, hi) = last.iter().fold((f64::MAX, f64::MIN), |a, b| (a.0.min(b.c), a.1.max(b.c)));
                        let span = (hi - lo).max(1e-12);
                        let area = Rect::from_min_max(rect.left_top() + vec2(12.0, 62.0), rect.right_bottom() - vec2(12.0, 10.0));
                        let line: Vec<egui::Pos2> = last
                            .iter()
                            .enumerate()
                            .map(|(i, b)| pos2(area.left() + area.width() * i as f32 / (last.len() - 1) as f32, area.bottom() - area.height() * ((b.c - lo) / span) as f32))
                            .collect();
                        let color = if last[last.len() - 1].c >= last[0].c { pal.up } else { pal.down };
                        p.add(egui::Shape::line(line, Stroke::new(1.5, color)));
                    }
                    if res.clicked() {
                        open = Some(s.clone());
                    }
                }
            });
            ui.add_space(12.0);
            ui.columns(2, |cols| {
                cols[0].label(RichText::new(format!("{}  Biggest moves today", icon::TREND_UP)).font(bold(14.0)));
                let mut movers: Vec<(&Symbol, f64)> = symbols.iter().filter_map(|s| Some((s, self.quotes.get(s)?.1))).collect();
                movers.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
                for (s, change) in movers.into_iter().take(6) {
                    if cols[0].button(RichText::new(format!("{}   {change:+.2}%", s.name)).color(if change >= 0.0 { pal.up } else { pal.down })).clicked() {
                        open = Some(s.clone());
                    }
                }
                cols[1].label(RichText::new(format!("{}  Saved layouts", icon::LAYOUT)).font(bold(14.0)));
                if self.state.saved.is_empty() {
                    cols[1].label(RichText::new("Save one from the layout button above the chart.").color(pal.mute));
                }
                for name in self.state.saved.keys() {
                    if cols[1].button(format!("{}  {name}", icon::SQUARES_FOUR)).clicked() {
                        layout = Some(name.clone());
                    }
                }
            });
        });
        if let Some(s) = open {
            self.set_symbol(s);
            self.home = false;
        }
        if let Some(l) = layout.and_then(|n| self.state.saved.get(&n).cloned()) {
            self.state.layout = l;
            self.state.sanitize();
            self.active = 0;
            self.views.iter_mut().for_each(View::reset);
            self.home = false;
        }
    }
}
