//! The timeframe picker: every timeframe by what it counts, and the person's own.

use super::*;
use openview::core::{is_ticks, label, parts, secs, timeframe as make, Unit, COMMON};

/// The rows of the picker, as TradingView groups them.
const GROUPS: [(&str, &[usize]); 5] = [
    ("Ticks", &[13, 14, 15, 16]),
    ("Seconds", &[17, 18, 19, 20, 21]),
    ("Minutes", &[0, 1, 2, 3, 4]),
    ("Hours", &[5, 6, 7, 8, 9]),
    ("Days and up", &[10, 11, 12, 22, 23, 24]),
];

/// What a timeframe is, for a hint.
fn told(tf: usize) -> String {
    let (unit, n) = parts(tf);
    let word = unit.name().to_lowercase();
    let word = if n == 1 { word.trim_end_matches('s') } else { &word };
    match unit {
        Unit::Tick => format!("A new candle every {} price change{}", if n == 1 { String::new() } else { n.to_string() }, if n == 1 { "" } else { "s" }).replace("every  ", "every "),
        _ => format!("{n} {word} in each candle"),
    }
}

/// The most candles kept of a chart that was not scrolled back. Tick charts grow fast.
pub(super) fn most(tf: usize) -> usize {
    if is_ticks(tf) { 3000 } else { 6000 }
}

/// The furthest a chart can be scrolled back, in candles.
const FAR: usize = 10_000;

impl App {
    pub(super) fn set_timeframe(&mut self, i: usize, tf: usize) {
        self.state.layout.panes[i].tf = tf;
        self.views[i].reset();
    }

    /// The usual timeframes side by side where there is room, and a button with all of them.
    pub(super) fn timeframes(&mut self, ui: &mut egui::Ui, i: usize) {
        let tf = self.state.layout.panes[i].tf;
        let wide = ui.available_width() > 1250.0;
        let mut face = format!("{}  {}", label(tf), icon::CARET_DOWN);
        if wide {
            // One from the menu joins the row while it is in use.
            let row: Vec<usize> = (0..COMMON).chain((tf >= COMMON).then_some(tf)).collect();
            ui.scope(|ui| {
                let mut mark = motion::Choice::new(ui);
                for k in row {
                    let res = ui.selectable_label(tf == k, label(k));
                    mark.saw(&res, tf == k);
                    if res.on_hover_text(told(k)).clicked() {
                        self.set_timeframe(i, k);
                    }
                }
                mark.end(ui, "tf");
            });
            face = icon::CARET_DOWN.to_string();
        }
        self.timeframe_menu(ui, i, face);
    }

    pub(super) fn timeframe_menu(&mut self, ui: &mut egui::Ui, i: usize, face: String) {
        let tf = self.state.layout.panes[i].tf;
        // A press inside must not close it: the custom one is typed there.
        let config = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let (res, _) = egui::containers::menu::MenuButton::new(face).config(config).ui(ui, |ui| {
            if let Some(k) = self.timeframe_picker(ui, tf) {
                self.set_timeframe(i, k);
                ui.close();
            }
        });
        named(res.on_hover_text("All timeframes"), &format!("Timeframe, now {}", label(tf)));
    }

    pub(super) fn timeframe_picker(&mut self, ui: &mut egui::Ui, now: usize) -> Option<usize> {
        let phone = kit::finger() || kit::phone(ui.ctx());
        let mut chosen = None;
        let mute = ui.visuals().weak_text_color();
        let size = if phone { vec2(50.0, 44.0) } else { vec2(44.0, 26.0) };
        let screen = ui.ctx().content_rect();
        ui.set_width(if phone { (screen.width() - 40.0).min(360.0) } else { 400.0 });
        let high = screen.height() - if phone { 90.0 } else { 80.0 };
        egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, if phone { 4.0 } else { 6.0 });
            let lit = ui.visuals().selection.bg_fill;
            let mut mark = motion::Choice::new(ui);
            let line = |ui: &mut egui::Ui, title: &str, body: &mut dyn FnMut(&mut egui::Ui)| {
                if phone {
                    ui.label(RichText::new(title).size(12.0).color(mute));
                    ui.horizontal_wrapped(|ui| body(ui));
                } else {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(vec2(88.0, size.y), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_width(88.0);
                            ui.label(RichText::new(title).size(12.0).color(mute));
                        });
                        // The box that keeps the lines under each other.
                        ui.vertical(|ui| ui.horizontal_wrapped(|ui| body(ui)));
                    });
                }
            };
            for (title, list) in GROUPS {
                line(ui, title, &mut |ui| {
                    for &k in list {
                        let chip = egui::Button::selectable(now == k, label(k)).min_size(size);
                        let res = ui.add(chip);
                        mark.saw(&res, now == k);
                        if res.on_hover_text(told(k)).clicked() {
                            chosen = Some(k);
                        }
                    }
                });
            }
            let mut gone = None;
            if !self.state.custom_tfs.is_empty() {
                line(ui, "Yours", &mut |ui| {
                    for &k in &self.state.custom_tfs {
                        // The name and its cross stay together when the line wraps.
                        ui.allocate_ui_with_layout(vec2(size.x + 30.0, size.y), Layout::left_to_right(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let res = ui.add(egui::Button::selectable(now == k, label(k)).min_size(size));
                            mark.saw(&res, now == k);
                            if res.on_hover_text(told(k)).clicked() {
                                chosen = Some(k);
                            }
                            let cross = egui::Button::new(RichText::new(icon::X).size(11.0).color(mute)).frame(false).min_size(vec2(if phone { 30.0 } else { 18.0 }, size.y));
                            if named(ui.add(cross).on_hover_text("Remove"), &format!("Remove {}", label(k))).clicked() {
                                gone = Some(k);
                            }
                        });
                    }
                });
            }
            mark.end(ui, "tf-all");
            if let Some(k) = gone {
                self.state.custom_tfs.retain(|x| *x != k);
            }
            ui.separator();
            line(ui, "Make one", &mut |ui| {
                let (n, unit) = &mut self.new_tf;
                *n = (*n).clamp(1, unit.most());
                // Looks like a box to type in, not like one more choice.
                ui.visuals_mut().widgets.inactive.weak_bg_fill = ui.visuals().widgets.hovered.weak_bg_fill;
                let number = egui::DragValue::new(n).range(1..=unit.most()).speed(0.1);
                named(ui.add_sized(vec2(if phone { 64.0 } else { 52.0 }, size.y), number), "How many");
                ui.visuals_mut().selection.bg_fill = lit;
                let mut mark = motion::Choice::new(ui);
                for u in Unit::ALL {
                    let short = match u {
                        Unit::Minute => "min",
                        Unit::Month => "month",
                        _ => u.name(),
                    };
                    let word = if matches!(u, Unit::Minute | Unit::Month) { short.to_string() } else { short.trim_end_matches('s').to_lowercase() };
                    let word = if u == Unit::Second { "sec".to_string() } else { word };
                    let res = named(ui.add(egui::Button::selectable(*unit == u, word).min_size(vec2(0.0, size.y))), u.name());
                    if res.clicked() {
                        *unit = u;
                    }
                    mark.saw(&res, *unit == u);
                }
                mark.end(ui, "tf-unit");
            });
            let made = make(self.new_tf.1, self.new_tf.0);
            line(ui, "", &mut |ui| {
                let Some(k) = made else { return };
                ui.visuals_mut().widgets.inactive.weak_bg_fill = ui.visuals().widgets.hovered.weak_bg_fill;
                let have = k < TIMEFRAMES.len() || self.state.custom_tfs.contains(&k);
                let text = if have { format!("Show {}", label(k)) } else { format!("{}  Add {}", icon::PLUS, label(k)) };
                if ui.add(egui::Button::new(text).min_size(vec2(0.0, size.y))).on_hover_text(told(k)).clicked() {
                    // 60 minutes is the hour above; only a new one is kept.
                    if !have {
                        self.state.custom_tfs.push(k);
                        self.state.custom_tfs.sort_by_key(|k| (parts(*k).0 as u8, secs(*k), parts(*k).1));
                    }
                    chosen = Some(k);
                }
            });
        });
        chosen
    }

    /// Asks for older candles once a chart was scrolled back to near its first one.
    pub(super) fn look_back(&mut self) {
        for i in 0..self.state.layout.count {
            let (key, v) = (self.key(i), &self.views[i]);
            let len = self.bars.get(&key).map_or(0, Vec::len);
            if len == 0 || v.replay.is_some() || v.visible.0 > 60 || v.visible.1 == 0 {
                continue;
            }
            // Asked once for each length: a source with nothing older is not asked again.
            let asked = self.depth.entry(key).or_insert((0, 0));
            if len > asked.1 && len < FAR {
                *asked = ((len + 1000).max(asked.0).min(FAR), len);
            }
        }
    }

    /// Older candles went to the front of a chart: a replay counts from its first one.
    pub(super) fn moved_on(&mut self, key: &Key, by: isize) {
        for i in 0..self.state.layout.count {
            let pane = &self.state.layout.panes[i];
            if (&pane.symbol, pane.tf) == (&key.0, key.1) {
                let v = &mut self.views[i];
                v.replay = v.replay.map(|n| n.saturating_add_signed(by).max(2));
            }
        }
    }

    /// Drops the oldest candles of a chart that has run for long.
    pub(super) fn trim(&mut self, key: &Key) {
        let most = most(key.1).max(self.depth.get(key).map_or(0, |d| d.0 + 1000));
        if let Some(bars) = self.bars.get_mut(key).filter(|b| b.len() > most) {
            bars.drain(..1000);
            self.moved_on(key, -1000);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_timeframe_is_in_the_picker_once() {
        let mut all: Vec<usize> = GROUPS.iter().flat_map(|g| g.1).copied().collect();
        all.sort_unstable();
        assert_eq!(all, (0..TIMEFRAMES.len()).collect::<Vec<_>>());
        for (title, list) in &GROUPS[..4] {
            assert!(list.iter().all(|k| parts(*k).0.name() == *title), "{title}");
        }
    }

    #[test]
    fn hints_read_well() {
        let t = |s: &str| told(openview::core::read_timeframe(s).unwrap());
        assert_eq!([t("1T"), t("100T"), t("7m"), t("1M")], ["A new candle every price change", "A new candle every 100 price changes", "7 minutes in each candle", "1 month in each candle"]);
    }
}
