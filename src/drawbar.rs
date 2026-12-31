//! The controls of the selected drawing, in a bar that can be dragged anywhere.

use super::*;
use eframe::egui::color_picker::{color_edit_button_srgba, Alpha};
use openview::draw::{Drawing, Look, COLOURS};

/// A small floating strip with a grip to move it by.
fn strip(ctx: &egui::Context, id: &str, at: egui::Pos2, bounds: Rect, pal: Palette, body: impl FnOnce(&mut egui::Ui)) {
    egui::Area::new(egui::Id::unique(id)).order(egui::Order::Middle).movable(true).pivot(Align2::CENTER_CENTER).default_pos(at).constrain_to(bounds).show(ctx, |ui| {
        theme::solid(ui.style()).inner_margin(4).show(ui, |ui| {
            // Too wide for the chart (a phone): the controls wrap to a second row.
            ui.set_max_width((bounds.width() - 16.0).max(120.0));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if phone::compact(ui.ctx()) || crate::kit::finger() {
                    ui.spacing_mut().interact_size = vec2(44.0, 44.0);
                    ui.spacing_mut().button_padding.x = 13.0;
                }
                // A button moves to the next row whole; its words do not break.
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.add(egui::Label::new(RichText::new(icon::DOTS_SIX_VERTICAL).size(18.0).color(pal.mute)).selectable(false)).on_hover_cursor(egui::CursorIcon::Grab);
                body(ui);
            });
        });
    });
}

fn swatch(ui: &mut egui::Ui, glyph: &str, tip: &str, value: &mut Option<[u8; 4]>, fallback: Color32) {
    let now = value.map_or(fallback, |c| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]));
    let mut picked = now;
    // The copy sign in egui's colour picker.
    crate::theme::need_glyphs(ui.ctx(), "\u{1F4CB}");
    // The sign and its colour stay on one row.
    if ui.layout().main_wrap() && ui.available_size_before_wrap().x < 72.0 {
        ui.end_row();
    }
    ui.label(RichText::new(glyph).size(18.0));
    named(color_edit_button_srgba(ui, &mut picked, Alpha::OnlyBlend).on_hover_text(tip), tip);
    if picked != now {
        *value = Some(picked.to_srgba_unmultiplied());
    }
}

impl App {
    pub(super) fn drawing_bars(&mut self, ctx: &egui::Context, pal: Palette, chart: Rect) {
        self.selection_bar(ctx, pal, chart);
    }

    fn selection_bar(&mut self, ctx: &egui::Context, pal: Palette, chart: Rect) {
        let symbol = self.state.layout.panes[self.active].symbol.clone();
        let key = drawing_key(&symbol);
        let Some(i) = self.selected else { return };
        let templates = &mut self.state.templates;
        let Some(list) = self.state.drawings.get_mut(&key).filter(|l| i < l.len()) else { return };
        let (mut delete, mut clone, mut front, mut alert, mut settings) = (false, false, false, None, false);
        let d: &mut Drawing = &mut list[i];
        // A trend line's alert is set at its latest end.
        let level = d.at.last().map(|a| a.p);
        strip(ctx, "selected-drawing", pos2(chart.center().x, chart.top() + 30.0), chart, pal, |ui| {
            if matches!(d.tool, Tool::FibRetracement | Tool::FibExtension) {
                let fill = &mut self.state.smc.fib_drawn.fill;
                if named(ui.selectable_label(*fill, RichText::new(icon::PAINT_BUCKET).size(18.0)).on_hover_text("Fill on or off"), "Fill on or off").clicked() {
                    *fill ^= true;
                }
            }
            let menu = ui.menu_button(RichText::new(icon::SQUARES_FOUR).size(18.0), |ui| {
                if ui.button(format!("{}  Save as template", icon::FLOPPY_DISK)).clicked() && templates.len() < 20 {
                    let name = format!("{} {}", d.tool.name(), templates.len() + 1);
                    templates.push((name, d.look));
                }
                if ui.button(format!("{}  Reset to default", icon::ARROW_COUNTER_CLOCKWISE)).clicked() {
                    d.look = Look::default();
                }
                if !templates.is_empty() {
                    ui.separator();
                }
                let mut drop = None;
                for (k, (name, look)) in templates.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.button(name).clicked() {
                            d.look = *look;
                        }
                        if named(ui.add(egui::Button::new(icon::X).min_size(vec2(24.0, 24.0))).on_hover_text("Remove this template"), &format!("Remove the template {name}")).clicked() {
                            drop = Some(k);
                        }
                    });
                }
                if let Some(k) = drop {
                    templates.remove(k);
                }
            }).response;
            named(menu.on_hover_text("Templates"), "Templates");
            if d.tool == Tool::Highlight {
                let size = if phone::compact(ui.ctx()) || crate::kit::finger() { vec2(44.0, 44.0) } else { vec2(24.0, 24.0) };
                for (name, [r, g, b]) in COLOURS {
                    if named(ui.add(egui::Button::new("").fill(Color32::from_rgb(r, g, b)).min_size(size)).on_hover_text(name), name).clicked() {
                        d.look.color = Some([r, g, b, 255]);
                    }
                }
            }
            swatch(ui, icon::PENCIL_SIMPLE, "Line colour and opacity", &mut d.look.color, pal.accent);
            swatch(ui, icon::TEXT_T, "Text colour and opacity", &mut d.look.text, pal.ink);
            ui.menu_button(format!("{}  {}px", icon::MINUS, d.look.width), |ui| {
                for w in [1.0, 1.5, 2.0, 3.0, 4.0] {
                    ui.selectable_value(&mut d.look.width, w, format!("{}  {w} px", icon::LINE_SEGMENT));
                }
            }).response.on_hover_text("Line width");
            ui.menu_button(["Solid", "Dashed", "Dotted"][usize::from(d.look.dash.min(2))], |ui| {
                for (k, name) in [format!("{}  Solid", icon::MINUS), format!("{}  Dashed", icon::DOTS_THREE), format!("{}  Dotted", icon::DOTS_NINE)].into_iter().enumerate() {
                    ui.selectable_value(&mut d.look.dash, k as u8, name);
                }
            }).response.on_hover_text("Line style");
            if tool_button(ui, pal, icon::GEAR_SIX, "Style, text and points", false) {
                settings = true;
            }
            if named(ui.button(RichText::new(icon::ALARM).size(18.0)).on_hover_text("Alert at this price"), "Alert at this price").clicked() {
                alert = level;
            }
            let lock = if d.look.locked { icon::LOCK_SIMPLE } else { icon::LOCK_SIMPLE_OPEN };
            if tool_button(ui, pal, lock, if d.look.locked { "Unlock" } else { "Lock" }, d.look.locked) {
                d.look.locked = !d.look.locked;
            }
            delete = named(ui.button(RichText::new(icon::TRASH).size(18.0)).on_hover_text("Delete (Del)"), "Delete").clicked();
            let menu = ui.menu_button(RichText::new(icon::DOTS_THREE).size(18.0), |ui| {
                clone = ui.button(format!("{}  Clone", icon::COPY)).clicked();
                front = ui.button(format!("{}  Bring to front", icon::STACK_PLUS)).clicked();
            }).response;
            named(menu.on_hover_text("More"), "More");
        });
        self.drawing_open = (self.drawing_open || settings) && !delete;
        if clone {
            let mut copy = list[i].clone();
            for a in &mut copy.at {
                a.p *= 1.0005;
            }
            list.push(copy);
            self.selected = Some(list.len() - 1);
        }
        if front {
            let d = list.remove(i);
            list.push(d);
            self.selected = Some(list.len() - 1);
        }
        if delete {
            self.delete_selected();
        }
        if let Some(level) = alert {
            let key = self.key(self.active);
            let last = self.quotes.get(&symbol).map(|q| q.0).or_else(|| self.bars.get(&key).and_then(|b| b.last()).map(|b| b.c));
            if let Some(last) = last {
                self.state.alerts.push(Alert::new(symbol.clone(), level, last));
                self.toast = Some((format!("Alert on {} at {}", symbol.name, price(level)), Instant::now()));
            }
        }
    }

    /// Everything about the selected drawing, on three pages.
    pub(super) fn drawing_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let key = drawing_key(&self.state.layout.panes[self.active].symbol);
        self.drawing_open &= self.selected.is_some_and(|i| self.state.drawings.get(&key).is_some_and(|l| i < l.len()));
        let Some(t) = dialog_open(ctx, "drawing", self.drawing_open) else { return };
        let Some(d) = self.selected.and_then(|i| self.state.drawings.get_mut(&key).and_then(|l| l.get_mut(i))) else { return };
        let page_id = egui::Id::unique("drawing-page");
        let mut page: u8 = ctx.data(|m| m.get_temp(page_id)).unwrap_or(u8::from(d.tool == Tool::Text));
        let mut open = true;
        let title = d.tool.name();
        dialog(ctx, title, "drawing", t, Align2::CENTER_CENTER, 0.0, &mut open, |ui| {
            kit::width(ui, 380.0);
            ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
            ui.horizontal(|ui| {
                let mut mark = motion::Choice::new(ui);
                for (k, (glyph, name)) in [(icon::PALETTE, "Style"), (icon::TEXT_T, "Text"), (icon::CROSSHAIR, "Points")].into_iter().enumerate() {
                    mark.value(ui, &mut page, k as u8, format!("{glyph}  {name}"));
                }
                mark.end(ui, "drawing-page");
            });
            if matches!(d.tool, Tool::FibRetracement | Tool::FibExtension) && ui.button(format!("{}  Fibonacci levels and layout", icon::STAIRS)).clicked() {
                ui.ctx().data_mut(|m| {
                    m.insert_temp(egui::Id::unique("fib-page"), true);
                    m.insert_temp(egui::Id::unique("fib-ask"), true);
                });
            }
            // The label of a horizontal line always sits at the right.
            let aligns = d.tool != Tool::HLine;
            let look = &mut d.look;
            motion::page(ui, "drawing-pages", usize::from(page), |ui| match page {
                0 => {
                    ui.horizontal(|ui| swatch(ui, icon::PENCIL_SIMPLE, "Line colour and opacity", &mut look.color, pal.accent));
                    ui.add(egui::Slider::new(&mut look.width, 0.5..=8.0).text("Line width"));
                    ui.horizontal(|ui| {
                        let mut mark = motion::Choice::new(ui);
                        for (k, name) in ["Solid", "Dashed", "Dotted"].into_iter().enumerate() {
                            mark.value(ui, &mut look.dash, k as u8, name);
                        }
                        mark.end(ui, "drawing-dash");
                    });
                    motion::check(ui, &mut look.locked, format!("{}  Locked in place", icon::LOCK_SIMPLE));
                }
                1 => {
                    ui.add(egui::TextEdit::multiline(&mut d.text).hint_text("Write on this drawing").desired_rows(3).desired_width(f32::INFINITY));
                    ui.add(egui::Slider::new(&mut look.size, 9.0..=48.0).step_by(1.0).text("Size"));
                    ui.horizontal(|ui| {
                        ui.toggle_value(&mut look.bold, format!("{}  Bold", icon::TEXT_B));
                        if aligns {
                            let mut mark = motion::Choice::new(ui);
                            for (k, (glyph, name)) in [(icon::TEXT_ALIGN_LEFT, "Align left"), (icon::TEXT_ALIGN_CENTER, "Align centre"), (icon::TEXT_ALIGN_RIGHT, "Align right")].into_iter().enumerate() {
                                named(mark.value(ui, &mut look.align, k as u8, glyph).on_hover_text(name), name);
                            }
                            mark.end(ui, "drawing-align");
                        }
                    });
                    ui.horizontal(|ui| swatch(ui, icon::TEXT_T, "Text colour", &mut look.text, pal.ink));
                    ui.horizontal(|ui| {
                        let mut on = look.back.is_some();
                        if motion::check(ui, &mut on, "Background").changed() {
                            look.back = on.then_some(pal.panel2.to_srgba_unmultiplied());
                        }
                        if on {
                            swatch(ui, icon::PAINT_BUCKET, "Background colour", &mut look.back, pal.panel2);
                        }
                    });
                }
                _ => {
                    for (k, a) in d.at.iter_mut().enumerate().take(4) {
                        ui.horizontal(|ui| {
                            ui.label(format!("Price {}", k + 1));
                            let speed = (a.p.abs() / 10_000.0).max(0.00001);
                            ui.add_enabled(!look.locked, egui::DragValue::new(&mut a.p).speed(speed).max_decimals(5));
                        });
                    }
                }
            });
        });
        ctx.data_mut(|m| m.insert_temp(page_id, page));
        let ask = ctx.data_mut(|m| m.remove_temp::<bool>(egui::Id::unique("fib-ask"))).is_some();
        self.fib_open |= ask;
        // While it fades out it must not open itself again.
        self.drawing_open &= open && !ask;
    }
}
