//! Messages in the lower right: up to three, newest at the foot. One slides in from the
//! side, the others make room, and it leaves the way it came.

use super::*;

/// Seconds a message stays unless it is one that must be closed.
const STAYS: u64 = 8;
/// Seconds that deleted drawings can be had back.
pub(super) const UNDO: u64 = 6;
const MOST: usize = 3;

pub(super) struct Toast {
    /// When it was raised, which also tells it from the others.
    at: Instant,
    text: String,
    /// The drawings that were deleted, for the card with Undo.
    undo: Option<usize>,
    sticky: bool,
    born: Instant,
    gone: Option<Instant>,
    high: f32,
}

impl Toast {
    fn new(at: Instant, text: String, undo: Option<usize>, sticky: bool) -> Toast {
        Toast { at, text, undo, sticky, born: Instant::now(), gone: None, high: 0.0 }
    }
}

/// Which to let go so that no more than three stay: the oldest that may go by itself, or
/// else the oldest.
fn spare(live: &[(Instant, bool)]) -> Option<usize> {
    if live.len() <= MOST {
        return None;
    }
    let by_age = |only_loose: bool| live.iter().enumerate().filter(|(_, t)| !only_loose || !t.1).min_by_key(|(_, t)| t.0).map(|(i, _)| i);
    by_age(true).or_else(|| by_age(false))
}

impl App {
    /// Take in what was raised since the last frame, and let the old ones go.
    fn sort_toasts(&mut self) {
        if let Some((text, at)) = self.toast.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(STAYS) || self.sticky == Some(*at)) {
            if !self.toasts.iter().any(|t| t.at == *at && t.undo.is_none()) {
                let toast = Toast::new(*at, text.clone(), None, self.sticky == Some(*at));
                self.toasts.push(toast);
            }
        }
        let offer = self.wiped.as_ref().filter(|w| w.2.elapsed() < Duration::from_secs(UNDO)).map(|w| (w.2, w.1.len()));
        if let Some((at, n)) = offer {
            if !self.toasts.iter().any(|t| t.at == at && t.undo.is_some()) {
                self.toasts.push(Toast::new(at, String::new(), Some(n), false));
            }
        }
        for t in self.toasts.iter_mut().filter(|t| t.gone.is_none()) {
            let over = match t.undo {
                Some(_) => offer.map(|o| o.0) != Some(t.at),
                None => !t.sticky && t.at.elapsed() >= Duration::from_secs(STAYS),
            };
            if over {
                t.gone = Some(Instant::now());
            }
        }
        loop {
            let live: Vec<usize> = (0..self.toasts.len()).filter(|&i| self.toasts[i].gone.is_none()).collect();
            let ages: Vec<(Instant, bool)> = live.iter().map(|&i| (self.toasts[i].at, self.toasts[i].sticky || self.toasts[i].undo.is_some())).collect();
            let Some(i) = spare(&ages) else { break };
            self.toasts[live[i]].gone = Some(Instant::now());
        }
        self.toasts.retain(|t| t.gone.is_none_or(|g| g.elapsed().as_secs_f32() < motion::CLOSE));
    }

    pub(super) fn toasts(&mut self, ctx: &egui::Context, pal: Palette) {
        self.sort_toasts();
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("toast-up"), pass));
        let mut room = 40.0;
        let (mut back, mut closed) = (false, None);
        for k in (0..self.toasts.len()).rev() {
            let toast = &self.toasts[k];
            let (at, undo, sticky) = (toast.at, toast.undo, toast.sticky);
            let id = egui::Id::unique(("toast", at, undo.is_some()));
            let coming = motion::entered(ctx, toast.born.elapsed().as_secs_f32(), motion::TIME);
            let going = toast.gone.map_or(0.0, |g| motion::entered(ctx, g.elapsed().as_secs_f32(), motion::CLOSE));
            let live = toast.gone.is_none();
            let t = coming * (1.0 - going);
            let up = motion::measure(ctx, id.with("up"), room, room, false);
            let shown = egui::Area::new(id).anchor(Align2::RIGHT_BOTTOM, [-16.0, -up]).fade_in(false).show(ctx, |ui| {
                ui.set_opacity(t);
                let glass = self.state.blur && blur::ready(ui.ctx());
                let mut frame = theme::solid(ui.style());
                if glass {
                    frame.fill = frame.fill.gamma_multiply(theme::GLASS);
                }
                frame.show(ui, |ui| {
                    // As wide as its words, but a long message wraps.
                    let words = &self.toasts[k].text;
                    let wide = ui.painter().layout_no_wrap(format!("{}  {words}", icon::BELL_RINGING), theme::ui_font(14.0), Color32::WHITE).size().x;
                    ui.set_max_width(wide.max(300.0).min(560.0).min(ui.ctx().content_rect().width() - 48.0) + 2.0);
                    let line = |text: String| egui::Label::new(RichText::new(text).color(Color32::from(pal.ink)).size(14.0)).wrap();
                    match undo {
                        None => {
                            ui.add(line(format!("{}  {words}", icon::BELL_RINGING)));
                            if sticky && ui.button(format!("{}  Close", icon::X)).clicked() && live {
                                closed = Some(k);
                            }
                        }
                        Some(n) => {
                            let row = ui.horizontal(|ui| {
                                ui.add(line(format!("{}  Deleted {n} drawing{}", icon::TRASH, if n == 1 { "" } else { "s" })));
                                let size = if phone::compact(ctx) || kit::finger() { vec2(88.0, 44.0) } else { vec2(64.0, 28.0) };
                                // A fading card does nothing.
                                if ui.add(egui::Button::new(format!("{}  Undo", icon::ARROW_COUNTER_CLOCKWISE)).min_size(size)).clicked() && live {
                                    back = true;
                                }
                            });
                            // The time that is left, draining.
                            let (bar, _) = ui.allocate_exact_size(vec2(row.response.rect.width(), 2.0), Sense::hover());
                            let gone = egui::emath::easing::sin_in_out((at.elapsed().as_secs_f32() / UNDO as f32).min(1.0));
                            ui.painter().rect_filled(bar, 1.0, pal.line);
                            ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * (1.0 - gone), bar.height())), 1.0, pal.accent);
                            if live {
                                ui.ctx().request_repaint();
                            }
                        }
                    }
                });
            });
            let by = vec2(40.0 * (1.0 - t), 0.0);
            motion::slide(&shown.response, by);
            if self.state.blur {
                blur::paint(ctx, shown.response.rect.translate(by), ctx.global_style().visuals.menu_corner_radius.nw, t);
            }
            self.toasts[k].high = shown.response.rect.height();
            if live {
                room += self.toasts[k].high + 8.0;
            }
        }
        if let Some(k) = closed {
            let at = self.toasts[k].at;
            self.toasts[k].gone = Some(Instant::now());
            self.toasts[k].sticky = false;
            if self.sticky == Some(at) {
                self.sticky = None;
            }
            if self.toast.as_ref().is_some_and(|t| t.1 == at) {
                self.toast = None;
            }
        }
        if back {
            if let Some((key, list, _)) = self.wiped.take() {
                put_back(&mut self.state.drawings, key, list);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_stay_and_the_oldest_loose_one_goes() {
        let now = Instant::now();
        let t = |ms: u64| now + Duration::from_millis(ms);
        assert_eq!(spare(&[(t(0), false), (t(1), false), (t(2), false)]), None);
        assert_eq!(spare(&[(t(0), true), (t(1), false), (t(2), false), (t(3), false)]), Some(1));
        assert_eq!(spare(&[(t(3), true), (t(1), true), (t(2), true), (t(0), true)]), Some(3));
    }
}
