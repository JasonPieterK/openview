//! Limit and stop orders waiting at the broker, on the chart: a dashed line and a tag each.
//! Dragging one asks for another price; across the market price it turns from a limit into a
//! stop order, or stops there, as the settings say.

use crate::app::trade::{lots, Ask};
use crate::canvas::{ink_on, label};
use crate::chart::Trade;
use crate::extras::stroked;
use crate::theme::{self, mono, ui_font};
use crate::trade_lines::Place;
use eframe::egui::{self, pos2, vec2, Align2, CursorIcon, Rect, Sense, Stroke};
use egui_phosphor::regular as icon;
use openview::mt5::Resting;

const TAG: f32 = 18.0;

/// Where an order dragged to `to` ends: its price, and whether it is a stop order there.
/// `edge` is the price it would be done at now.
fn settle(buy: bool, stop: bool, to: f64, edge: Option<f64>, flip: bool) -> (f64, bool) {
    let Some(edge) = edge else { return (to, stop) };
    if flip {
        return (to, (to > edge) == buy);
    }
    // A buy stop or a sell limit waits above the price, the other two below it.
    let above = stop == buy;
    (if above { to.max(edge) } else { to.min(edge) }, stop)
}

fn words(o: &Resting, stop: bool, at: f64) -> String {
    format!("{} {} {} \u{b7} {}", if o.buy { "Buy" } else { "Sell" }, if stop { "stop" } else { "limit" }, lots(o.volume), label(at))
}

pub fn show(ui: &egui::Ui, at: &Place, t: &Trade, book: Option<(f64, f64)>, y: impl Fn(f64) -> f32, value: impl Fn(f32) -> f64) -> Option<Ask> {
    let (pal, main) = (at.pal, at.main);
    let id = egui::Id::unique(("order-lines", at.index));
    let held: Option<(u64, f32)> = ui.data(|d| d.get_temp(id));
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mut ask = None;
    for o in &t.resting {
        let mine = held.filter(|h| h.0 == o.ticket);
        let edge = book.map(|(bid, ask)| if o.buy { ask } else { bid });
        let (level, stop) = match mine {
            Some((_, to)) => settle(o.buy, o.stop, value(to), edge, at.set.flip),
            None => (o.price, o.stop),
        };
        let mid = y(level);
        if !main.y_range().contains(mid) {
            continue;
        }
        let fill = theme::side_text(o.buy, ui.visuals().dark_mode);
        let left = if at.set.full { main.left() } else { main.right() - main.width() * 0.3 };
        let grip = ui.interact(Rect::from_x_y_ranges(left.max(main.left() + 180.0)..=main.right(), mid - 5.0..=mid + 5.0), id.with(o.ticket), Sense::drag());
        let lit = grip.hovered() || mine.is_some();
        stroked(at.painter, vec![pos2(left, mid), pos2(main.right(), mid)], Stroke::new(1.0 + 0.8 * crate::motion::presence(ui.ctx(), grip.id, lit), fill), 1);
        if lit {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if let Some(p) = grip.interact_pointer_pos().filter(|_| grip.dragged() && ui.input(|i| i.pointer.is_decidedly_dragging())) {
            ui.data_mut(|d| d.insert_temp(id, (o.ticket, p.y.clamp(main.top(), main.bottom()))));
        }
        if grip.drag_stopped() {
            ui.data_mut(|d| d.remove::<(u64, f32)>(id));
            if level != o.price {
                ask = Some(Ask::Move { ticket: o.ticket, price: level, stop });
            }
        }
        let text = at.painter.layout_no_wrap(words(o, stop, level), mono(11.0), ink_on(fill));
        let r = Rect::from_min_size(pos2(at.right - 12.0 - TAG - text.size().x - 10.0, mid - TAG / 2.0), vec2(text.size().x + 10.0, TAG));
        at.painter.rect_filled(r, 3.0, fill);
        at.painter.galley(r.min + vec2(5.0, (TAG - text.size().y) / 2.0), text, ink_on(fill));
        let close = Rect::from_min_size(pos2(r.right() + 4.0, r.top()), vec2(TAG, TAG));
        let near = pointer.is_some_and(|p| main.contains(p) && (p.y - mid).abs() < 14.0);
        if at.set.controls.now(near, crate::kit::finger()) {
            let res = ui.interact(close, id.with(("cancel", o.ticket)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
            let over = crate::motion::hover(&res);
            at.painter.rect_filled(close, 3.0, pal.panel2.lerp_to_gamma(pal.down, over));
            at.painter.text(close.center(), Align2::CENTER_CENTER, icon::X, ui_font(11.0), pal.ink.lerp_to_gamma(pal.panel, over));
            res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Cancel order {}", words(o, o.stop, o.price))));
            if res.on_hover_text("Cancel order").clicked() {
                ask = Some(Ask::Cancel(o.ticket));
            }
        }
    }
    // A drag whose order is gone is over.
    if held.is_some() && ask.is_none() && !ui.input(|i| i.pointer.any_down()) {
        ui.data_mut(|d| d.remove::<(u64, f32)>(id));
    }
    ask
}

#[cfg(test)]
mod tests {
    use super::settle;

    #[test]
    fn dragged_orders_flip_or_stop_at_the_price() {
        // A buy limit at 90, the price at 100, pulled to 110.
        assert_eq!(settle(true, false, 110.0, Some(100.0), true), (110.0, true));
        assert_eq!(settle(true, false, 110.0, Some(100.0), false), (100.0, false));
        assert_eq!(settle(true, false, 95.0, Some(100.0), true), (95.0, false));
        // A sell stop below, pulled above it.
        assert_eq!(settle(false, true, 110.0, Some(100.0), true), (110.0, false));
        assert_eq!(settle(false, true, 110.0, Some(100.0), false), (100.0, true));
        assert_eq!(settle(false, false, 110.0, Some(100.0), false), (110.0, false));
        assert_eq!(settle(true, true, 95.0, None, true), (95.0, true));
    }
}
