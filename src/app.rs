//! Window layout: toolbar, drawing tools, watchlist, panels and dialogs.

use crate::blur;
use crate::kit;
use crate::cue::{self, Cue};
use crate::motion;
use crate::chart::{self, price, Action, Ctx, View};
use crate::theme::{self, bold, mono, Palette};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, Layout, Rect, RichText, Sense, Stroke};
use egui_phosphor::regular as icon;
use openview::core::{merge, Bar, Source, Symbol, TIMEFRAMES};
use openview::draw::{Anchor, Tool};
use openview::feed::{Event, Feeds, Key, Want};
use openview::indicators::inputs::{Kind as Kinds, Spec};
use openview::indicators::{Kind, by_id, ALL};
use openview::overlays::LEVEL_NAMES;
use openview::tiles::Card;
use openview::watch::{Line, Spot};
use openview::state::{drawing_key, Alert, ChartType, State, Study};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(PartialEq)]
enum Picking {
    Main,
    Watch,
}

pub struct App {
    state: State,
    path: PathBuf,
    saved: String,
    saved_at: Instant,
    feeds: Feeds,
    pace: std::sync::Arc<crate::pace::Pace>,
    bars: HashMap<Key, Vec<Bar>>,
    quotes: HashMap<Symbol, (f64, f64)>,
    books: HashMap<Symbol, (f64, f64)>,
    trade: trade::Trading,
    guard: lock_view::Guard,
    levels_open: bool,
    updates: settings::Updates,
    fib_open: bool,
    news: news_view::News,
    news_open: bool,
    /// When the covered edges were last read, at what screen size, and what they were.
    insets: (Instant, Option<Rect>, [i32; 4]),
    colours_open: bool,
    agent: Option<std::sync::mpsc::Receiver<openview::agent::Request>>,
    agent_open: bool,
    /// Agent calls waiting for data.
    agent_waits: Vec<app_tools::Wait>,
    account: Option<account::Account>,
    account_open: bool,
    switching: accounts::Switching,
    second: second::Second,
    setup: setup::Setup,
    replay: replay::Replay,
    /// The Pine Script being written, if the editor is open.
    pine: Option<pine_editor::Editor>,
    /// Charts the source has nothing for.
    nodata: HashMap<openview::feed::Key, String>,
    /// How far each waiting chart's history has come.
    loading: HashMap<openview::feed::Key, f32>,
    /// Account reset was pressed once.
    wipe_armed: bool,
    /// Email and password as typed.
    login: [String; 2],
    /// What the agent changed, and the states to go back to.
    log: Vec<(Instant, String)>,
    undo: Vec<State>,
    look_name: String,
    /// Text of the six level boxes while the window is open.
    level_text: [String; 6],
    symbols: BTreeMap<u8, Vec<String>>,
    status: BTreeMap<u8, (bool, String)>,
    views: Vec<View>,
    active: usize,
    tool: Option<Tool>,
    pending: Vec<Anchor>,
    selected: Option<usize>,
    /// The label drawing whose text box already has the keyboard.
    label_focused: Option<usize>,
    #[cfg(target_os = "android")]
    typing: typing::Typing,
    /// Earlier drawings, for Ctrl+Z, and how they look now.
    past: Vec<BTreeMap<String, Vec<openview::draw::Drawing>>>,
    present: BTreeMap<String, Vec<openview::draw::Drawing>>,
    /// Digits typed to change the timeframe.
    typed_tf: String,
    /// The timeframe being made in the picker.
    new_tf: (i64, openview::core::Unit),
    /// Charts scrolled back past their first candle: how many candles they want, and how many
    /// they had when that was asked.
    depth: HashMap<Key, (usize, usize)>,
    /// Gold, bitcoin and oil under this broker's names.
    top: Vec<Symbol>,
    /// Counts the symbol lists that came in, so that the picker knows when to look again.
    lists: u32,
    found: symbols::Found,
    /// The symbol whose small chart the picker shows, and its timeframe.
    preview: Option<Key>,
    /// When this MetaTrader account's symbols first came, for swapping dead ones.
    account_at: Option<Instant>,
    /// MetaTrader symbols that have to be in its Market Watch to get prices.
    needed: Vec<String>,
    marks: symbols::Marks,
    kind_tab: Option<symbols::Kind>,
    /// The settings window, and the page it is on.
    settings: Option<usize>,
    settings_page: usize,
    /// Everything as it was when the settings window opened, for its Cancel.
    before: Option<settings_tabs::Before>,
    template_name: String,
    /// The toast that stays until it is closed, by when it came.
    sticky: Option<Instant>,
    /// Up to when releases were announced.
    announced: i64,
    drawing_open: bool,

    magnet: bool,
    picking: Option<Picking>,
    query: String,
    indicators_open: bool,
    category: &'static str,
    editing: Option<usize>,
    /// The indicator whose inputs are being asked before it is added: its chart and place.
    adding: Option<(usize, usize)>,
    editing_tab: usize,
    alert_open: bool,
    alert_price: String,
    layout_name: String,
    toast: Option<(String, Instant)>,
    /// Drawings the trash button removed, under which symbol and when, for Undo.
    wiped: Option<(String, Vec<openview::draw::Drawing>, Instant)>,
    replayed: Instant,
    speed: f32,
    /// The newest deal seen, to notice a stop or target being hit.
    last_deal: Option<u64>,
    /// Which dialogs were open last frame.
    shown: u32,
    /// Theme blend and motion flag last applied to the style.
    styled: (f32, String),
    /// Last tick per symbol: when and in which direction.
    ticks: HashMap<Symbol, (Instant, bool)>,
    /// When each symbol's first price came in, to tell a price that stands still.
    first_quote: HashMap<Symbol, Instant>,
    /// The messages on screen, newest last, up to three.
    toasts: Vec<toasts::Toast>,
    /// The typed timeframe, kept while its box fades out.
    typed_shown: String,
    /// The phone's sheets.
    menu_sheet: bool,
    tf_sheet: bool,
    picking_last: &'static str,
    editing_last: usize,
    stage: motion::Stage,
    /// A watchlist row that is closing before it is removed.
    leaving: Option<(Symbol, Instant)>,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[path = "typing.rs"]
mod typing;
#[path = "legal.rs"]
mod legal;
#[path = "app_agent.rs"]
mod app_agent;
#[path = "app_tools.rs"]
mod app_tools;

#[path = "account.rs"]
mod account;
#[path = "accounts.rs"]
pub(crate) mod accounts;
#[path = "second.rs"]
mod second;
#[path = "flags.rs"]
mod flags;
#[path = "setup.rs"]
mod setup;
#[path = "replay.rs"]
mod replay;
#[path = "dock.rs"]
mod dock;
#[path = "pill.rs"]
mod pill;
#[path = "settings.rs"]
pub(super) mod settings;
#[path = "settings_tabs.rs"]
mod settings_tabs;
#[path = "chart_info.rs"]
mod chart_info;
#[path = "symbols.rs"]
mod symbols;
#[path = "drawbar.rs"]
mod drawbar;
#[path = "pine_editor.rs"]
mod pine_editor;
#[path = "trade.rs"]
pub(crate) mod trade;
#[path = "lock_view.rs"]
mod lock_view;
#[path = "phone.rs"]
mod phone;
#[path = "toasts.rs"]
mod toasts;
#[path = "news_view.rs"]
mod news_view;
#[path = "frames.rs"]
mod frames;

/// The hourly timeframe in `TIMEFRAMES`.
const H1: usize = 5;

fn src_id(s: Source) -> u8 {
    s as u8
}
fn src_name(s: Source) -> &'static str {
    match s {
        Source::Binance if openview::feed::on_backup() => "Bybit",
        Source::Binance => "Binance",
        Source::Mt5 => "MetaTrader 5",
    }
}

fn tool_glyph(t: Tool) -> &'static str {
    match t {
        Tool::Trend => icon::LINE_SEGMENT,
        Tool::Ray => icon::ARROW_UP_RIGHT,
        Tool::Extended => icon::ARROWS_OUT_SIMPLE,
        Tool::Arrow => icon::ARROW_FAT_UP,
        Tool::HLine => icon::MINUS,
        Tool::HRay => icon::ARROW_LINE_RIGHT,
        Tool::VLine => icon::LINE_VERTICAL,
        Tool::Cross => icon::PLUS,
        Tool::Channel => icon::EQUALS,
        Tool::Pitchfork => icon::GIT_FORK,
        Tool::FibRetracement => icon::ROWS,
        Tool::FibExtension => icon::STAIRS,
        Tool::FibFan => icon::ANGLE,
        Tool::FibTimeZones => icon::COLUMNS,
        Tool::Rect => icon::RECTANGLE,
        Tool::Highlight => icon::HIGHLIGHTER,
        Tool::Ellipse => icon::CIRCLE,
        Tool::Triangle => icon::TRIANGLE,
        Tool::Brush => icon::PAINT_BRUSH,
        Tool::Text => icon::TEXT_T,
        Tool::PriceLabel => icon::TAG,
        Tool::Measure => icon::RULER,
    }
}

fn kind_glyph(k: ChartType) -> &'static str {
    match k {
        ChartType::Candles => icon::CHART_BAR,
        ChartType::Hollow => icon::RECTANGLE_DASHED,
        ChartType::HeikinAshi => icon::CHART_BAR_HORIZONTAL,
        ChartType::Bars => icon::BARCODE,
        ChartType::Line => icon::CHART_LINE,
        ChartType::StepLine => icon::STEPS,
        ChartType::Area => icon::MOUNTAINS,
        ChartType::Baseline => icon::ARROWS_IN_LINE_VERTICAL,
    }
}

/// Square icon button with a tooltip; lit when `on`.
fn tool_button(ui: &mut egui::Ui, pal: Palette, glyph: &str, tip: &str, on: bool) -> bool {
    let lit = motion::lit(ui, on);
    let text = RichText::new(glyph).size(18.0).color(pal.mute.lerp_to_gamma(pal.on, lit));
    let mut b = egui::Button::new(text).min_size(if kit::finger() { vec2(44.0, 44.0) } else { vec2(30.0, 28.0) });
    if lit > 0.0 {
        b = b.fill(pal.accent.gamma_multiply(lit));
    }
    named(ui.add(b).on_hover_text(tip), tip).clicked()
}

/// A switch that is on most of the time: a faint ground, not the accent's solid block.
fn quiet_button(ui: &mut egui::Ui, pal: Palette, glyph: &str, tip: &str, on: bool) -> bool {
    let lit = motion::lit(ui, on);
    let text = RichText::new(glyph).size(18.0).color(pal.mute.lerp_to_gamma(Color32::from(pal.ink), lit));
    let mut b = egui::Button::new(text).min_size(if kit::finger() { vec2(44.0, 44.0) } else { vec2(30.0, 28.0) });
    if lit > 0.0 {
        b = b.fill(pal.line.gamma_multiply(0.6 * lit));
    }
    named(ui.add(b).on_hover_text(tip), tip).clicked()
}

/// One data source in the status bar: a dot, hollow while it is switched off, and its name.
fn source_dot(ui: &mut egui::Ui, pal: Palette, id: &str, line: &str, trouble: bool, off: bool) -> egui::Response {
    let warn = motion::over(ui.ctx(), egui::Id::unique(("source", id)), trouble, motion::TIME, motion::CLOSE);
    let color = pal.mute.lerp_to_gamma(if pal.bg.intensity() < 0.5 { Color32::from_rgb(245, 158, 11) } else { Color32::from_rgb(180, 83, 9) }, warn);
    let words = ui.painter().layout_no_wrap(line.to_string(), theme::ui_font(12.0), color);
    let high = words.size().y.max(if kit::finger() { 32.0 } else { 20.0 });
    let (rect, res) = ui.allocate_exact_size(vec2(words.size().x + 22.0, high), Sense::hover());
    let dot = pos2(rect.left() + 7.0, rect.center().y);
    if off {
        ui.painter().circle_stroke(dot, 3.0, Stroke::new(1.2, color));
    } else {
        ui.painter().circle_filled(dot, 3.5, color);
    }
    ui.painter().galley(pos2(rect.left() + 16.0, rect.center().y - words.size().y / 2.0), words, color);
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, line));
    res
}

/// Gives an icon-only control a name for screen readers.
fn named(res: egui::Response, name: &str) -> egui::Response {
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, res.enabled(), name));
    res
}

/// A symbol name cut to what the top bar has room for.
fn short(name: &str) -> String {
    match name.char_indices().nth(14) {
        Some(_) => name.chars().take(13).chain(['\u{2026}']).collect(),
        None => name.to_string(),
    }
}

/// The buttons at the right of the top bar, beside the gear.
#[derive(Clone, Copy, PartialEq)]
enum Extra {
    Tags,
    Layouts,
    Setup,
}

/// How many of the top bar's extras fit beside the gear, most wanted first. Once one
/// is left out, the "more" button needs room too.
fn fitting(room: f32, widths: &[f32]) -> usize {
    let icon = if kit::finger() { 52.0 } else { 42.0 };
    if icon + widths.iter().sum::<f32>() <= room {
        return widths.len();
    }
    let mut used = 2.0 * icon;
    widths.iter().take_while(|&&w| {
        used += w;
        used <= room
    }).count()
}

/// Puts deleted drawings back under `key`, before any drawn since.
fn put_back<T>(all: &mut BTreeMap<String, Vec<T>>, key: String, mut old: Vec<T>) {
    old.append(all.entry(key.clone()).or_default());
    all.insert(key, old);
}

/// A window that eases in from just below its place and eases out again.
#[allow(clippy::too_many_arguments)]
/// A question mark that explains something hard on hover.
fn help(ui: &mut egui::Ui, explain: &str) {
    ui.add(egui::Label::new(RichText::new(icon::QUESTION).size(15.0)).sense(Sense::hover())).on_hover_text(explain);
}

/// Solid, dashed or dotted, each drawn as it looks.
fn dash_picker(ui: &mut egui::Ui, dash: &mut u8) {
    ui.spacing_mut().item_spacing.x = 2.0;
    for (k, name) in ["Solid", "Dashed", "Dotted"].into_iter().enumerate() {
        let (rect, res) = ui.allocate_exact_size(vec2(if kit::finger() { 44.0 } else { 30.0 }, ui.spacing().interact_size.y), Sense::click());
        let chosen = usize::from(*dash) == k;
        let visuals = ui.visuals();
        let (back, ink) = if chosen { (visuals.selection.bg_fill, visuals.selection.stroke.color) } else { (visuals.widgets.inactive.bg_fill.gamma_multiply(0.5), visuals.text_color()) };
        ui.painter().rect_filled(rect, 5.0, back);
        let ends = vec![pos2(rect.left() + 5.0, rect.center().y), pos2(rect.right() - 5.0, rect.center().y)];
        crate::extras::stroked(ui.painter(), ends, egui::Stroke::new(2.0, ink), k as u8);
        res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, name));
        if res.on_hover_text(name).clicked() {
            *dash = k as u8;
        }
    }
}

/// Width (0: standard) and dash of a line kept as plain numbers.
fn line_controls(ui: &mut egui::Ui, width: &mut f32, dash: &mut u8) {
    let mut w = if *width > 0.0 { *width } else { 1.0 };
    if ui.add(egui::DragValue::new(&mut w).range(0.5..=6.0).speed(0.05).suffix(" px")).on_hover_text("Line width").changed() {
        *width = w;
    }
    dash_picker(ui, dash);
}

/// Shown, colour, width and dash of one line of an indicator.
fn style_row(ui: &mut egui::Ui, name: Option<&str>, style: &mut openview::state::PlotStyle, standard: Color32, width: f32) {
    ui.horizontal(|ui| {
        let mut shown = !style.hidden;
        let tick = egui::Checkbox::new(&mut shown, name.unwrap_or(""));
        let changed = match name {
            Some(_) => ui
                .allocate_ui_with_layout(vec2(130.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_width(130.0);
                    ui.add(tick).changed()
                })
                .inner,
            None => ui.add(tick).on_hover_text("Show").changed(),
        };
        if changed {
            style.hidden = !shown;
        }
        let mut c = style.color.unwrap_or([standard.r(), standard.g(), standard.b()]);
        if ui.color_edit_button_srgb(&mut c).changed() {
            style.color = Some(c);
        }
        let mut w = style.width.unwrap_or(width);
        if ui.add(egui::DragValue::new(&mut w).range(0.5..=6.0).speed(0.05).suffix(" px")).on_hover_text("Line width").changed() {
            style.width = Some(w);
        }
        dash_picker(ui, &mut style.dash);
    });
}

/// An indicator's typed settings, by group: switches, menus, numbers and colours, the ones
/// that belong together on one line.
fn typed_inputs(ui: &mut egui::Ui, specs: &[Spec], values: &mut Vec<f64>, columns: usize) {
    *values = openview::indicators::inputs::clean(specs, values);
    let mut groups = Vec::new();
    let mut k = 0;
    while k < specs.len() {
        let end = specs[k..].iter().position(|s| s.group != specs[k].group).map_or(specs.len(), |n| k + n);
        groups.push((k, end));
        k = end;
    }
    kit::wall(ui, columns, groups, |ui, (k, end)| {
        let group = specs[k].group;
        // The first setting of each line.
        let lines: Vec<usize> = (k..end).filter(|&i| !specs[i].beside).collect();
        let until = |i: usize| (i + 1..end).find(|&j| !specs[j].beside).unwrap_or(end);
        kit::heading(ui, group);
        if specs[k].name == "Level" {
            // Short lines, many of them: two columns, as on TradingView.
            egui::Grid::new(group).num_columns(2).spacing([24.0, 4.0]).show(ui, |ui| {
                for pair in lines.chunks(2) {
                    for &i in pair {
                        ui.horizontal(|ui| (i..until(i)).for_each(|j| typed_input(ui, &specs[j], j, "", &mut values[j])));
                    }
                    ui.end_row();
                }
            });
        } else {
            for i in lines {
                ui.horizontal(|ui| {
                    if specs[i].kind != Kinds::Switch {
                        input_name(ui, 190.0, specs[i].name);
                    }
                    for j in i..until(i) {
                        typed_input(ui, &specs[j], j, specs[i].name, &mut values[j]);
                    }
                });
            }
        }
    });
}

/// The name of a setting, at the left of a column `wide` wide.
fn input_name(ui: &mut egui::Ui, wide: f32, name: &str) {
    ui.allocate_ui_with_layout(vec2(wide, 22.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(wide);
        ui.add(egui::Label::new(name).wrap());
    });
}

/// One control. `line` is the name its line starts with.
fn typed_input(ui: &mut egui::Ui, spec: &Spec, k: usize, line: &str, v: &mut f64) {
    // A word before a colour that shares its line with other colours.
    if spec.beside && spec.kind == Kinds::Colour && line == "Color" {
        ui.label(RichText::new(spec.name.trim_end_matches(" Color")).size(12.0));
    }
    let res = match spec.kind {
        Kinds::Switch => {
            let mut on = *v > 0.0;
            let res = if line.is_empty() {
                named(motion::check(ui, &mut on, ""), "Show this level")
            } else {
                // As wide as the names of the other lines, so that what follows lines up.
                ui.allocate_ui_with_layout(vec2(190.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(190.0);
                    motion::check(ui, &mut on, spec.name)
                })
                .inner
            };
            *v = f64::from(u8::from(on));
            res
        }
        Kinds::Whole(lo, hi) => ui.add(egui::DragValue::new(v).range(lo..=hi).speed(0.2).max_decimals(0)),
        Kinds::Number(lo, hi, step) => ui.add(egui::DragValue::new(v).range(lo..=hi).speed(step).max_decimals(3).custom_formatter(|v, _| ((v * 1000.0).round() / 1000.0).to_string())),
        Kinds::Pick(list) => {
            egui::ComboBox::from_id_salt(("typed", k)).selected_text(list[(*v as usize).min(list.len() - 1)]).show_ui(ui, |ui| {
                for (n, t) in list.iter().enumerate() {
                    ui.selectable_value(v, n as f64, *t);
                }
            })
            .response
        }
        Kinds::Timeframe => {
            egui::ComboBox::from_id_salt(("typed", k)).selected_text(spec.text(*v)).show_ui(ui, |ui| {
                ui.selectable_value(v, 0.0, "Chart");
                for (name, secs) in openview::indicators::inputs::menu() {
                    ui.selectable_value(v, secs as f64, name);
                }
            })
            .response
        }
        Kinds::Colour => {
            let mut c = openview::indicators::inputs::unpack(*v);
            let res = ui.color_edit_button_srgba_unmultiplied(&mut c);
            if res.changed() {
                *v = openview::indicators::inputs::pack(c);
            }
            res
        }
    };
    if spec.beside {
        res.on_hover_text(spec.name);
    }
}

/// The layout switches of the Fibonacci drawings.
fn fib_controls(ui: &mut egui::Ui, style: &mut openview::smc::FibStyle) {
    kit::group(ui, "Layout", |ui| {
        kit::row(ui, icon::TEXT_ALIGN_RIGHT, "Labels position", "", |ui| kit::seg(ui, &mut style.left, &[(false, "Right"), (true, "Left")]));
        kit::toggle(ui, icon::PAINT_BUCKET, "Fill", "Colour between the lines", &mut style.fill);
        kit::toggle(ui, icon::PALETTE, "One colour", "All levels in the text colour, as on TradingView; off uses each level's colour", &mut style.plain);
        kit::toggle(ui, icon::ARROWS_DOWN_UP, "Reverse", "Count 0 from the other end", &mut style.reverse);
        kit::toggle(ui, icon::ARROW_LINE_LEFT, "Extend left", "", &mut style.extend_left);
        kit::toggle(ui, icon::ARROW_LINE_RIGHT, "Extend right", "", &mut style.extend_right);
        kit::toggle(ui, icon::PERCENT, "Level numbers", "Such as 0.618", &mut style.ratio);
        kit::toggle(ui, icon::TAG, "Prices", "", &mut style.value);
        kit::toggle(ui, icon::LINE_SEGMENT, "Swing line", "Dashed line through the swing points", &mut style.trend);
    });
}

use crate::theme::group_colour;


/// An indicator's group on a cover of its colour, or a tick once it is on the chart.
fn group_tag(ui: &mut egui::Ui, group: &str, dark: bool, added: bool, wide: bool, pal: Palette) {
    if added {
        let note = if wide { format!("{} added", icon::CHECK) } else { icon::CHECK.to_string() };
        ui.label(RichText::new(note).size(12.0).color(pal.mute));
    } else if wide {
        egui::Frame::new().fill(group_colour(group).gamma_multiply(0.22)).corner_radius(10.0).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
            ui.label(RichText::new(group).size(12.0).strong().color(crate::theme::group_ink(group, dark)));
        });
    }
}

/// A tile of the layouts menu.
const TILE: egui::Vec2 = vec2(84.0, 68.0);

/// A picture of `count` charts side by side or in a grid, with its name under it.
fn layout_tile(ui: &mut egui::Ui, count: usize, name: &str, on: bool) -> egui::Response {
    let (rect, res) = ui.allocate_exact_size(TILE, Sense::click());
    res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let lift = motion::hover(&res);
    let chosen = motion::presence(ui.ctx(), res.id.with("on"), on);
    let v = ui.visuals();
    let (ink, faint, accent) = (v.text_color(), v.weak_text_color(), v.selection.stroke.color);
    let ground = v.widgets.inactive.bg_fill.gamma_multiply(0.45 + 0.4 * lift);
    let p = ui.painter();
    let picture = Rect::from_min_size(rect.min, vec2(rect.width(), rect.height() - 18.0));
    p.rect_filled(picture, 8.0, ground);
    p.rect_stroke(picture, 8.0, Stroke::new(1.5, accent.gamma_multiply(chosen)), egui::StrokeKind::Inside);
    let (columns, rows) = match count {
        2 => (2, 1),
        4 => (2, 2),
        _ => (1, 1),
    };
    let inner = picture.shrink(7.0);
    let size = vec2((inner.width() - 3.0 * (columns - 1) as f32) / columns as f32, (inner.height() - 3.0 * (rows - 1) as f32) / rows as f32);
    let line = faint.lerp_to_gamma(ink, chosen);
    for k in 0..columns * rows {
        let cell = Rect::from_min_size(inner.min + vec2((k % columns) as f32 * (size.x + 3.0), (k / columns) as f32 * (size.y + 3.0)), size);
        p.rect_stroke(cell, 3.0, Stroke::new(1.0, faint.gamma_multiply(0.7)), egui::StrokeKind::Inside);
        let points = [(0.15, 0.72), (0.34, 0.5), (0.52, 0.64), (0.7, 0.3), (0.85, 0.4)].map(|(x, y)| cell.min + vec2(cell.width() * x, cell.height() * y));
        p.line(points.to_vec(), Stroke::new(1.2, line));
    }
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_string(), theme::ui_font(12.0), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 4.0);
    let words = p.layout_job(job);
    p.galley(pos2(rect.center().x - words.size().x / 2.0, rect.bottom() - words.size().y), words, ink);
    kit::ring(ui, &res, rect, 8);
    res.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// How to read an indicator, from the table in the README.
fn about_indicator(id: &str) -> Option<&'static str> {
    const README: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"));
    README.lines().find_map(|line| {
        let mut cells = line.strip_prefix("| ")?.split(" | ");
        if !cells.next()?.split(", ").any(|c| c.strip_prefix('`').and_then(|c| c.strip_suffix('`')) == Some(id)) {
            return None;
        }
        cells.nth(2).map(|d| d.trim_end_matches(" |"))
    })
}

/// A dashed level line across a preview's pane.
fn dashed_level(p: &egui::Painter, rect: Rect, y: f32, color: Color32) {
    crate::extras::stroked(p, vec![pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0, color), 1);
}

/// The icon for what an indicator draws, in its group's colour.
fn kind_icon(ui: &mut egui::Ui, ind: &openview::indicators::Indicator) {
    let glyph = match openview::indicators::kind(ind.id) {
        Kind::Line => icon::CHART_LINE,
        Kind::Bands => icon::ARROWS_OUT_LINE_VERTICAL,
        Kind::Histogram => icon::CHART_BAR,
        Kind::Dots => icon::DOTS_THREE,
        Kind::Boxes => icon::RECTANGLE,
    };
    ui.label(RichText::new(glyph).color(group_colour(ind.category)));
}

/// How far a dialog is in, or None once it is closed; on its way out it paints its last
/// picture, so nothing it shows has to exist any more and nothing in it can be pressed.
fn dialog_open(ctx: &egui::Context, id: &str, on: bool) -> Option<f32> {
    let t = motion::presence(ctx, egui::Id::unique((id, "t")), on);
    if on {
        return Some(t);
    }
    let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::unique(id));
    if t <= 0.0 {
        motion::closed(ctx, layer);
        return None;
    }
    let from = dialog_from(ctx, id);
    if let Some(rect) = motion::closing(ctx, layer, from, t) {
        if blur_on(ctx) {
            blur::paint(ctx, rect, ctx.global_style().visuals.window_corner_radius.nw, from.opacity(t));
        }
        // The picture behind it is kept until it has gone.
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("dialog-fading"), pass));
    }
    None
}

/// Where a dialog comes from, which is also where it goes.
fn dialog_from(ctx: &egui::Context, id: &str) -> motion::From {
    if kit::phone(ctx) {
        motion::From::Below
    } else {
        motion::From::Point(ctx.data(|d| d.get_temp(egui::Id::unique((id, "origin")))).unwrap_or(ctx.content_rect().center()))
    }
}

fn dialog(ctx: &egui::Context, title: &str, id: &str, t: f32, open: &mut bool, body: impl FnOnce(&mut egui::Ui)) {
    let phone = kit::phone(ctx);
    let short = kit::short(ctx);
    let mut frame = egui::Frame::window(&ctx.global_style()).inner_margin(if short { 10 } else { 16 });
    frame.fill = ctx.global_style().visuals.panel_fill;
    // Where the press that opened it landed.
    let origin_id = egui::Id::unique((id, "origin"));
    let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::unique(id));
    if !ctx.memory(|m| m.areas().visible_last_frame(&layer)) {
        let pressed = ctx.input(|i| i.pointer.latest_pos()).unwrap_or(ctx.content_rect().center());
        ctx.data_mut(|d| d.insert_temp(origin_id, pressed));
    }
    let from = dialog_from(ctx, id);
    let radius = ctx.global_style().visuals.window_corner_radius.nw;
    // How far a phone's sheet is pulled down by its head, as the finger has it.
    let drag_id = origin_id.with("pull");
    if !ctx.memory(|m| m.areas().visible_last_frame(&layer)) {
        ctx.data_mut(|d| d.remove::<f32>(drag_id));
    }
    let mut pulled: f32 = ctx.data(|d| d.get_temp(drag_id)).unwrap_or(0.0);
    let mut holding = false;
    if phone {
        frame.corner_radius.sw = 0;
        frame.corner_radius.se = 0;
    }
    // A little of the window shows through; with nothing blurred behind it, only a very little.
    frame.fill = frame.fill.gamma_multiply(match blur_on(ctx) {
        true if blur::ready(ctx) => theme::GLASS,
        true => 0.94,
        false => 1.0,
    });
    // A box opened without a press has no picture yet. It stays unseen for the frames the
    // picture takes, or it would be in it.
    let now = ctx.cumulative_frame_nr();
    let since_id = origin_id.with("since");
    if !ctx.memory(|m| m.areas().visible_last_frame(&layer)) {
        ctx.data_mut(|d| d.insert_temp(since_id, now));
    }
    let waiting = blur_on(ctx) && !blur::ready(ctx) && ctx.data(|d| d.get_temp::<u64>(since_id)).is_some_and(|s| now - s < 3);
    if waiting {
        ctx.request_repaint();
    }
    let clear = if waiting { 0.0 } else { from.opacity(t) };
    let frame = frame.multiply_with_opacity(clear);
    let (glyph, sub) = kit::about(id);
    let screen = ctx.content_rect();
    let (anchor, at) = if phone {
        (Align2::CENTER_BOTTOM, vec2(0.0, 0.0))
    } else if short {
        // A low screen gives the box all of its height.
        (Align2::CENTER_TOP, vec2(0.0, 4.0))
    } else {
        (Align2::CENTER_CENTER, vec2(0.0, 0.0))
    };
    // Where the person dragged it to, from where it would be; a phone's sheet stays put.
    let moved_id = egui::Id::unique((id, "moved"));
    let mut moved: egui::Vec2 = if phone { egui::Vec2::ZERO } else { ctx.data(|d| d.get_temp(moved_id)).unwrap_or_default() };
    let last = ctx.memory(|m| m.area_rect(egui::Id::unique(id)));
    let bounds = screen;
    let at = at + moved;
    let screen = screen.size();
    // The frame and the header take the rest.
    let high = screen.y - if short { 90.0 } else { 130.0 };
    kit::set_room(ctx, high);
    let shown = egui::Window::new(title)
        .id(egui::Id::unique(id))
        .title_bar(false)
        .frame(frame)
        .fade_in(false)
        .fade_out(false)
        .collapsible(false)
        .resizable(false)
        .anchor(anchor, at)
        .show(ctx, |ui| {
            ui.set_opacity(clear);
            // The strip along the top drags it. Laid down first, so the buttons on it stay buttons.
            if let Some(rect) = last.filter(|_| !phone) {
                let strip = Rect::from_min_size(rect.min, vec2(rect.width(), if title.is_empty() { 40.0 } else { 64.0 }));
                let res = ui.interact(strip, moved_id, Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
                if res.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    moved += res.drag_delta();
                }
            }
            if phone {
                ui.set_width(screen.x - 32.0);
                // The handle, and the head under it, pull the sheet down and away.
                let grip = Rect::from_center_size(pos2(ui.max_rect().center().x, ui.cursor().top() - if short { 5.0 } else { 9.0 }), vec2(36.0, 4.0));
                ui.painter().rect_filled(grip, 2.0, ui.visuals().weak_text_color().gamma_multiply(0.6));
                if let Some(rect) = last {
                    let strip = Rect::from_min_size(rect.min, vec2(rect.width(), if title.is_empty() { 40.0 } else { 64.0 }));
                    let res = ui.interact(strip, drag_id, Sense::drag());
                    if res.dragged() {
                        // Upwards there is nothing: it stays.
                        pulled = (pulled + res.drag_delta().y).max(0.0);
                        holding = true;
                    }
                    if res.drag_stopped() {
                        let speed = ui.input(|i| i.pointer.velocity().y);
                        if pulled > (rect.height() * 0.3).min(120.0) || speed > 600.0 && pulled > 12.0 {
                            *open = false;
                        } else {
                            pulled = 0.0;
                        }
                    }
                }
            }
            // As wide as the body: a box that held something wider before shrinks back.
            let wide_id = origin_id.with("wide");
            if let Some(wide) = ui.ctx().data(|d| d.get_temp::<f32>(wide_id)).filter(|_| !phone) {
                ui.set_max_width(wide);
            }
            // A box without a title brings a head of its own.
            if !title.is_empty() && kit::header(ui, glyph, title, sub, None) {
                *open = false;
            }
            // Taller content than the screen scrolls under the header.
            egui::ScrollArea::vertical().id_salt((id, "body")).max_height(high).min_scrolled_height(high).show(ui, |ui| {
                body(ui);
                let wide = ui.min_rect().width();
                ui.ctx().data_mut(|d| d.insert_temp(wide_id, wide));
            });
        });
    if let Some(window) = shown {
        // Never dragged off the screen: what would stick out is given back.
        let r = window.response.rect;
        let back = |low: f32, high: f32| if low < 0.0 { -low } else if high < 0.0 { high } else { 0.0 };
        // Only once dragged: on a box's first frame its place is not yet known.
        if moved != egui::Vec2::ZERO {
            moved.x += back(r.left() - bounds.left(), bounds.right() - r.right());
            moved.y += back(r.top() - bounds.top(), bounds.bottom() - r.bottom());
        }
        ctx.data_mut(|d| d.insert_temp(moved_id, moved));
        ctx.data_mut(|d| d.insert_temp(drag_id, pulled));
        // Held it follows the finger; let go it eases back.
        let down = if phone { motion::measure(ctx, drag_id.with("y"), pulled, 0.0, holding) } else { 0.0 };
        motion::lower(ctx, window.response.layer_id, down);
        let rect = window.response.rect.translate(vec2(0.0, down));
        let by = motion::opened(ctx, window.response.layer_id, rect, from, t);
        if blur_on(ctx) {
            blur::paint(ctx, by * rect, radius, clear);
        }
    }
}

/// The blur choice, kept where the popup shell can read it without the app.
fn blur_on(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("blur-on"))).unwrap_or(true)
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> App {
        theme::fonts(&cc.egui_ctx);
        let demo = std::env::var_os("OPENVIEW_DEMO").is_some();
        let path = std::env::var_os("OPENVIEW_STATE").map(PathBuf::from).unwrap_or_else(State::path);
        let state = State::load(&path);
        let light = if state.dark { 0.0 } else { 1.0 };
        let mut state = state;
        if let Some(tf) = state.opening_tf {
            state.layout.panes.iter_mut().for_each(|p| p.tf = tf);
        }
        theme::apply(&cc.egui_ctx, light, !motion::reduced(), &state.look, state.compact, state.corners);
        let ctx = cc.egui_ctx.clone();
        let trade = trade::Trading::load(&path);
        let pace = std::sync::Arc::new(crate::pace::Pace::new());
        let beat = pace.clone();
        let feeds = Feeds::start(demo, trade.prefs.mt5, move |now| {
            if let Some(after) = beat.wake(Instant::now(), now) {
                ctx.request_repaint_after(after);
            }
        });
        let saved = serde_json::to_string(&state).unwrap_or_default();
        App {
            views: (0..4).map(|_| View::default()).collect(),
            present: state.drawings.clone(),
            state,
            trade,
            guard: lock_view::Guard::load(&path),
            path,
            saved,
            saved_at: Instant::now(),
            feeds,
            pace,
            bars: HashMap::new(),
            quotes: HashMap::new(),
            books: HashMap::new(),
            levels_open: false,
            updates: Default::default(),
            fib_open: false,
            news: Default::default(),
            news_open: false,
            insets: (Instant::now(), None, [0; 4]),
            colours_open: false,
            agent: {
                // The demo never listens unless a test asks for it.
                let wanted = cfg!(not(target_os = "android")) && !demo || std::env::var_os("OPENVIEW_AGENT_FILE").is_some();
                let ctx = cc.egui_ctx.clone();
                wanted.then(|| openview::agent::serve(openview::agent::info_path(), move || ctx.request_repaint()).ok()).flatten()
            },
            agent_waits: Vec::new(),
            agent_open: false,
            account: (!demo).then(|| account::Account::start(cc.egui_ctx.clone())),
            account_open: false,
            switching: Default::default(),
            second: Default::default(),
            setup: Default::default(),
            replay: Default::default(),
            pine: None,
            nodata: HashMap::new(),
            loading: HashMap::new(),
            wipe_armed: false,
            login: Default::default(),
            log: Vec::new(),
            undo: Vec::new(),
            look_name: String::new(),
            level_text: Default::default(),
            symbols: BTreeMap::new(),
            status: BTreeMap::new(),
            active: 0,
            tool: None,
            pending: Vec::new(),
            selected: None,
            label_focused: None,
            #[cfg(target_os = "android")]
            typing: Default::default(),
            past: Vec::new(),
            typed_tf: String::new(),
            new_tf: (7, openview::core::Unit::Minute),
            depth: HashMap::new(),
            top: openview::core::locked(&[], true),
            lists: 0,
            found: Default::default(),
            preview: None,
            account_at: None,
            needed: Vec::new(),
            marks: Default::default(),
            kind_tab: None,
            settings: None,
            settings_page: 0,
            before: None,
            template_name: String::new(),
            sticky: None,
            announced: chrono::Utc::now().timestamp(),
            drawing_open: false,
            magnet: false,
            picking: None,
            query: String::new(),
            indicators_open: false,
            category: "All",
            editing: None,
            adding: None,
            editing_tab: 0,
            alert_open: false,
            alert_price: String::new(),
            layout_name: String::new(),
            toast: None,
            wiped: None,
            replayed: Instant::now(),
            speed: 1.0,
            last_deal: None,
            shown: 0,
            styled: (-1.0, String::new()),
            ticks: HashMap::new(),
            first_quote: HashMap::new(),
            toasts: Vec::new(),
            typed_shown: String::new(),
            menu_sheet: false,
            tf_sheet: false,
            picking_last: "",
            editing_last: 0,
            stage: Default::default(),
            leaving: None,
        }
    }

    fn key(&self, i: usize) -> Key {
        let p = &self.state.layout.panes[i];
        (p.symbol.clone(), p.tf)
    }

    fn touch(&mut self, key: &Key) {
        for (i, p) in self.state.layout.panes.iter().enumerate().take(4) {
            if p.symbol == key.0 && (p.tf == key.1 || Self::locks_of(p).contains(&key.1)) {
                self.views[i].dirty = true;
            }
        }
    }

    fn pump(&mut self, ctx: &egui::Context) {
        // Before the news is taken: what comes from here on asks for a frame of its own.
        self.pace.drawn(Instant::now());
        while let Ok(e) = self.feeds.events.try_recv() {
            if self.unwanted(&e) {
                continue;
            }
            match e {
                Event::NoData(key, why) => {
                    self.nodata.insert(key, why);
                }
                Event::Loading(key, at) => {
                    self.loading.insert(key, at);
                }
                Event::History(key, bars) => {
                    self.loading.remove(&key);
                    self.nodata.remove(&key);
                    let first = self.bars.get(&key).and_then(|b| b.first()).map(|b| b.t);
                    if let Some(t) = first {
                        self.moved_on(&key, bars.partition_point(|b| b.t < t) as isize);
                    }
                    self.bars.insert(key.clone(), bars);
                    self.touch(&key);
                }
                Event::Older(key, replaced, older) => {
                    if let Some(bars) = self.bars.get_mut(&key) {
                        let by = older.len() as isize - replaced as isize;
                        bars.splice(..replaced.min(bars.len()), older);
                        self.moved_on(&key, by);
                        self.touch(&key);
                    }
                }
                Event::Extend(key, newer) => {
                    if let Some(bars) = self.bars.get_mut(&key) {
                        bars.pop();
                        bars.extend(newer);
                        self.trim(&key);
                        self.touch(&key);
                    }
                }
                Event::Switched(src) => self.switched(src),
                Event::Bar(key, bar) => {
                    chart_info::broker_clock(&key, bar.t);
                    if let Some(bars) = self.bars.get_mut(&key) {
                        merge(bars, bar);
                        self.trim(&key);
                        self.touch(&key);
                    }
                }
                Event::Quote(symbol, last, change) => {
                    for a in self.state.alerts.iter_mut().filter(|a| a.symbol == symbol) {
                        if a.check(last) {
                            motion::pulse_start(ctx, a.price);
                            let (now, set) = (Instant::now(), &self.state.chart.alerts);
                            self.toast = Some((format!("{} reached {}", symbol.name, price(a.price)), now));
                            self.sticky = (!set.hide).then_some(now);
                            cue::play(Cue::Alert, set.tone, if self.state.sound && set.sound { set.volume } else { 0.0 }, self.state.vibrate);
                            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Critical));
                        }
                    }
                    if let Some(&(before, _)) = self.quotes.get(&symbol) {
                        if before != last {
                            self.ticks.insert(symbol.clone(), (Instant::now(), last > before));
                        }
                    }
                    self.first_quote.entry(symbol.clone()).or_insert_with(Instant::now);
                    self.quotes.insert(symbol, (last, change));
                }
                Event::BidAsk(symbol, bid, ask) => {
                    self.books.insert(symbol, (bid, ask));
                }
                Event::Symbols(src, names) => {
                    self.symbols.insert(src_id(src), names);
                    self.listed();
                }
                Event::Status(src, ok, text) => {
                    if src == Source::Mt5 && !ok {
                        self.trade.account = None;
                        self.trade.positions.clear();
                        // Silence while disconnected says nothing about the market.
                        self.first_quote.retain(|s, _| s.src != src);
                        self.ticks.retain(|s, _| s.src != src);
                    }
                    self.status.insert(src_id(src), (ok, text));
                }
                Event::Specs(list) => self.specs(list),
                Event::Login(ok, why) => self.logged_in(ok, why),
                Event::Seen(list, gone) => {
                    accounts::forget(&mut self.trade.prefs.accounts, &gone);
                    for (login, server) in list {
                        accounts::remember(&mut self.trade.prefs.accounts, login, &server, "");
                    }
                }
                Event::Pc(pc) => self.pc_told(pc.map(|p| *p)),
                Event::Account(a) => {
                    accounts::remember(&mut self.trade.prefs.accounts, a.login, &a.server, &a.name);
                    // The terminal is on it, so it has it.
                    if let Some(k) = self.trade.prefs.accounts.iter_mut().find(|k| k.login == a.login && k.server == a.server) {
                        k.hidden = false;
                    }
                    self.trade.one_click_follows(a.login);
                    self.trade.prefs.seen = true;
                    self.trade.account = Some(a);
                }
                Event::Positions(p) => self.trade.positions = p,
                Event::Resting(o) => self.trade.resting = o,
                Event::Deals(d) => {
                    self.trade.deals_at = Some(Instant::now());
                    let newest = d.iter().map(|d| d.ticket).max().unwrap_or(0);
                    if let Some(seen) = self.last_deal {
                        for deal in d.iter().filter(|x| x.ticket > seen && !x.entry && matches!(x.reason, 4 | 5)) {
                            let (cue, what) = if deal.reason == 4 { (Cue::StopHit, "Stop loss") } else { (Cue::TargetHit, "Take profit") };
                            self.toast = Some((format!("{what} hit on {}: {:+.2}", deal.symbol, deal.profit + deal.commission + deal.swap), Instant::now()));
                            self.cue(cue);
                        }
                    }
                    self.last_deal = Some(newest.max(self.last_deal.unwrap_or(0)));
                    self.trade.deals = d;
                }
                Event::Value(symbol, per_unit) => {
                    self.trade.values.insert(symbol, per_unit);
                }
                Event::Cost(c) => self.trade.cost = Some(c),
                Event::Traded(id, ok, why) => self.traded(id, ok, &why),
            }
        }
    }

    /// Timeframes whose own candles a pane's indicators need besides its own.
    fn locks_of(p: &crate::state::Pane) -> Vec<usize> {
        let mut out: Vec<usize> = p.studies.iter().filter(|s| !s.off).flat_map(|s| openview::indicators::needs(&s.id, &s.params)).filter(|&tf| tf != p.tf).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// MetaTrader is connected and logged in to an account, so an order can go through:
    /// the only time the chart shows Buy and Sell.
    fn mt5_ready(&self) -> bool {
        self.status.get(&src_id(Source::Mt5)).is_some_and(|s| s.0) && self.trade.account.as_ref().is_some_and(|a| a.login != 0)
    }

    fn levels_on(&self) -> bool {
        let table = self.state.pivot_table && self.state.layout.panes.iter().take(self.state.layout.count).any(|p| p.studies.iter().any(|s| s.id == "sr" && !s.off));
        table || self.levels_open || crate::canvas::wants_yesterday(&self.state.chart)
    }

    /// Yesterday for pane `i`: from hourly candles, since a short chart does not hold a whole day.
    fn pivot_bar(&self, i: usize, key: &Key) -> Option<Bar> {
        let pane = self.bars.get(key)?;
        let upto = self.views[i].replay.unwrap_or(pane.len()).min(pane.len());
        let last = pane.get(upto.checked_sub(1)?)?.t;
        let daily = openview::core::secs(key.1) >= 86400;
        let bars = if daily { &pane[..upto] } else { self.bars.get(&(key.0.clone(), H1))? };
        let end = bars.partition_point(|b| b.t <= last);
        // MetaTrader's times are already the broker's clock.
        let ahead = if key.0.src == Source::Binance { i64::from(self.state.pivot_day) * 3600 } else { 0 };
        openview::overlays::yesterday(&bars[..end], ahead)
    }

    fn wishes(&mut self) {
        let mut charts: Vec<Key> = Vec::new();
        for p in self.state.layout.panes.iter().take(self.state.layout.count) {
            for s in std::iter::once(&p.symbol) {
                let key = (s.clone(), p.tf);
                if !charts.contains(&key) {
                    charts.push(key);
                }
            }
        }
        for p in self.state.layout.panes.iter().take(self.state.layout.count) {
            for tf in Self::locks_of(p) {
                let key = (p.symbol.clone(), tf);
                if !charts.contains(&key) {
                    charts.push(key);
                }
            }
        }
        if self.levels_on() {
            for p in self.state.layout.panes.iter().take(self.state.layout.count) {
                let key = (p.symbol.clone(), H1);
                if openview::core::secs(p.tf) < 86400 && !charts.contains(&key) {
                    charts.push(key);
                }
            }
        }
        self.depth.retain(|k, _| charts.contains(k));
        let mut watch = self.state.watch.clone();
        watch.extend(self.locked().into_iter().filter(|s| !self.state.watch.contains(s)));
        for a in self.state.alerts.iter().filter(|a| !a.fired) {
            if !watch.contains(&a.symbol) {
                watch.push(a.symbol.clone());
            }
        }
        // What a phone asks for through the account.
        if let Some(a) = &self.account {
            for k in &a.wanted.charts {
                if !charts.contains(k) {
                    charts.push(k.clone());
                }
            }
            for s in &a.wanted.watch {
                if !watch.contains(s) {
                    watch.push(s.clone());
                }
            }
        }
        for k in self.agent_charts() {
            if !charts.contains(k) {
                charts.push(k.clone());
            }
        }
        // Recent series stay cached: a fast switch away and back may not reload them.
        if self.bars.len() > 40 {
            self.bars.retain(|k, _| charts.contains(k) || self.preview.as_ref() == Some(k));
        }
        self.keep_watched(&charts);
        // The picker's small chart: asked for after the line above, so that looking at a symbol
        // never adds it to Market Watch.
        if let Some(k) = self.preview.as_ref().filter(|k| self.picking.is_some() && !charts.contains(*k)) {
            charts.push(k.clone());
        }
        let mut depth: Vec<(Key, usize)> = self.depth.iter().filter(|d| d.1 .0 > 0).map(|(k, d)| (k.clone(), d.0)).collect();
        depth.sort_by(|a, b| (&a.0 .0.name, a.0 .1).cmp(&(&b.0 .0.name, b.0 .1)));
        let switch = self.switching.pending.map(|p| (p.0, p.1));
        self.feeds.want(Want { charts, watch, depth, switch });
    }

    fn set_symbol(&mut self, s: Symbol) {
        let p = &mut self.state.layout.panes[self.active];
        p.symbol = s;
        // A ratio of price to candles means nothing at another price.
        p.ratio = None;
        self.views[self.active].reset();
        self.selected = None;
        self.pending.clear();
    }


    fn top_bar(&mut self, ui: &mut egui::Ui, pal: Palette) {
        ui.horizontal(|ui| {
            // An unfolded phone held upright: every button still has to fit on one line.
            let tight = kit::finger() && ui.available_width() < 760.0;
            if kit::finger() {
                // Wide enough to press, also where a button is only its icon.
                ui.spacing_mut().button_padding.x = 14.0;
            }
            if tight {
                ui.spacing_mut().item_spacing.x = 3.0;
            }
            let i = self.active;
            let symbol = self.state.layout.panes[i].symbol.clone();
            let res = ui.add(egui::Button::new(RichText::new(format!("      {}", short(&symbol.name))).font(bold(14.0))).fill(pal.panel2)).on_hover_text(format!("Change symbol: {}", symbol.name));
            let res = named(res, &format!("Change symbol, now {}", symbol.name));
            let path = self.path_of(&symbol).to_string();
            self.marks.paint(ui.painter(), res.rect.left_center() + vec2(16.0, 0.0), &symbol, &path);
            if res.clicked() {
                self.picking = Some(Picking::Main);
                self.query.clear();
            }
            ui.separator();
            self.timeframes(ui, i);
            // Narrow windows keep the icons and drop the words.
            let roomy = ui.available_width() > 1000.0;
            let label = |glyph: &str, text: &str| if roomy { format!("{glyph}  {text}") } else { glyph.to_string() };
            ui.separator();
            let kind = self.state.layout.panes[i].kind;
            let kind_row = |k: ChartType| format!("{}  {}", kind_glyph(k), k.name());
            // 520: the seven buttons after it, then the gear and "more".
            let small = ui.available_width() < 520.0;
            let face = if small { kind_glyph(kind).to_string() } else { kind_row(kind) };
            let mut kinds = egui::ComboBox::from_id_salt("kind").height(360.0).selected_text(face);
            if small {
                // As wide as its icon, with no blank box after it.
                kinds = kinds.width(24.0);
            }
            let kinds = kinds.show_ui(ui, |ui| {
                for k in ChartType::ALL {
                    ui.selectable_value(&mut self.state.layout.panes[i].kind, k, kind_row(k));
                }
            });
            kinds.response.on_hover_text(format!("Chart type: {}", kind.name()));
            if self.state.layout.panes[i].kind != kind {
                self.views[i].born = Instant::now();
            }
            if named(ui.button(label(icon::NEWSPAPER, "News")).on_hover_text("Economic news: coming and past"), "News").clicked() {
                self.news_open = !self.news_open;
            }
            if named(ui.button(label(icon::FUNCTION, "Indicators")).on_hover_text("Indicators"), "Indicators").clicked() {
                self.indicators_open = !self.indicators_open;
                self.query.clear();
            }
            // What does not fit goes into "more", so the two ends never overlap.
            use Extra::*;
            const WANTED: [Extra; 3] = [Layouts, Setup, Tags];
            let finger = if kit::finger() { 10.0 } else { 0.0 };
            let widths = WANTED.map(|e| finger + match e {
                Setup if roomy => 112.0,
                _ => 42.0,
            });
            // The All / Average pair stands beside My setup, and takes its room first.
            let pair = if cfg!(target_os = "android") { 0.0 } else { 76.0 };
            let shown = &WANTED[..fitting(ui.available_width() - pair, &widths)];
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if tool_button(ui, pal, icon::GEAR_SIX, "Settings", self.settings.is_some()) {
                    self.settings = self.settings.is_none().then_some(self.settings_page);
                }
                const ORDER: [Extra; 3] = [Tags, Layouts, Setup];
                for e in ORDER.into_iter().filter(|e| shown.contains(e)) {
                    self.top_extra(ui, pal, e, false, roomy);
                }
                // The phone has this in its own menu.
                if !cfg!(target_os = "android") {
                    self.every_switch(ui, pal);
                }
                if shown.len() < ORDER.len() {
                    let more = ui.menu_button(RichText::new(icon::DOTS_THREE).size(18.0), |ui| {
                        for e in ORDER.into_iter().filter(|e| !shown.contains(e)) {
                            self.top_extra(ui, pal, e, true, roomy);
                        }
                    });
                    named(more.response.on_hover_text("More"), "More");
                }
            });
        });
    }

    /// One of the top bar's extras: a button in the bar, or a row in the "more" menu.
    fn top_extra(&mut self, ui: &mut egui::Ui, pal: Palette, extra: Extra, menu: bool, roomy: bool) {
        let item = |ui: &mut egui::Ui, glyph: &str, text: &str| ui.button(format!("{glyph}  {text}")).clicked();
        let verb = |hidden: bool| if hidden { "Show" } else { "Hide" };
        match extra {
            Extra::Tags => {
                let hidden = self.state.hide_tags;
                let hit = if menu { item(ui, icon::TAG, &format!("{} indicator names", verb(hidden))) } else { quiet_button(ui, pal, icon::TAG, "Hide or show indicator names", !hidden) };
                self.state.hide_tags ^= hit;
            }
            Extra::Layouts => {
                let face = if menu { RichText::new(format!("{}  Layouts", icon::LAYOUT)) } else { RichText::new(icon::LAYOUT).size(18.0) };
                // Stays open while the name is typed; a tile closes it itself.
                use egui::containers::menu::{MenuButton, MenuConfig, SubMenuButton};
                let stay = MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                let res = if menu {
                    SubMenuButton::new(face).config(stay).ui(ui, |ui| self.layouts_menu(ui)).0
                } else {
                    MenuButton::new(face).config(stay).ui(ui, |ui| self.layouts_menu(ui)).0
                };
                named(res.on_hover_text("Layouts"), "Layouts");
            }
            Extra::Setup => {
                let face = if menu || roomy { format!("{}  My setup", icon::STAR) } else { icon::STAR.to_string() };
                let res = ui.menu_button(face, |ui| self.setup_menu(ui)).response;
                named(res.on_hover_text("My setup, structure and zones"), "My setup");
            }
        }
    }

    /// One, two or four charts, and the layouts saved by name, as pictures to press.
    fn layouts_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_width(3.0 * TILE.x + 2.0 * ui.spacing().item_spacing.x);
        // A phone has room for one chart only.
        if !phone::compact(ui.ctx()) {
            ui.label(RichText::new("Charts").size(12.0).weak());
            ui.horizontal(|ui| {
                for (n, name) in [(1, "1 chart"), (2, "2 charts"), (4, "4 charts")] {
                    if layout_tile(ui, n, name, self.state.layout.count == n).clicked() {
                        self.set_charts(n);
                        ui.close();
                    }
                }
            });
            ui.add_space(4.0);
        }
        let saved: Vec<(String, usize)> = self.state.saved.iter().map(|(name, l)| (name.clone(), l.count)).collect();
        if !saved.is_empty() {
            ui.label(RichText::new("Saved").size(12.0).weak());
            ui.horizontal_wrapped(|ui| {
                for (name, count) in saved {
                    theme::need_glyphs(ui.ctx(), &name);
                    let res = layout_tile(ui, count, &name, false);
                    // Its bin sits in the picture's corner; pressing it does not open the layout.
                    let corner = Rect::from_min_size(pos2(res.rect.right() - 22.0, res.rect.top() + 2.0), vec2(20.0, 20.0));
                    let bin = ui.interact(corner, res.id.with("bin"), Sense::click());
                    bin.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Delete layout {name}")));
                    let shown = motion::hover(&bin);
                    ui.painter().rect_filled(corner, 5.0, ui.visuals().widgets.hovered.bg_fill.gamma_multiply(shown));
                    let ink = ui.visuals().weak_text_color().lerp_to_gamma(ui.visuals().text_color(), shown);
                    ui.painter().text(corner.center(), Align2::CENTER_CENTER, icon::TRASH, theme::ui_font(12.0), ink);
                    if bin.on_hover_text("Delete layout").clicked() {
                        self.state.saved.remove(&name);
                        self.state.saved_tiles.remove(&name);
                    } else if res.clicked() && self.state.open_layout(&name) {
                        self.active = 0;
                        self.views.iter_mut().for_each(View::reset);
                        ui.close();
                    }
                }
            });
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            let field = egui::TextEdit::singleline(&mut self.layout_name).hint_text("Layout name").desired_width(ui.available_width() - 84.0);
            ui.add(field);
            if ui.button(format!("{}  Save", icon::FLOPPY_DISK)).on_hover_text("Keep this chart, its indicators and the panels under the name typed").clicked() && !self.layout_name.trim().is_empty() {
                let name = self.layout_name.trim().to_string();
                let tiles = self.state.tiles().clone();
                self.state.saved_tiles.insert(name.clone(), tiles);
                self.state.saved.insert(name, self.state.layout.clone());
                self.layout_name.clear();
            }
        });
    }

    /// Shows one, two or four charts. The chart in use stays; new ones start as copies of it.
    fn set_charts(&mut self, count: usize) {
        let was = self.state.layout.panes.len();
        let mut active = self.active.min(was.saturating_sub(1));
        if active >= count {
            self.state.layout.panes.swap(0, active);
            self.views.swap(0, active);
            active = 0;
        }
        let like = self.state.layout.panes[active].clone();
        self.state.layout.panes.resize(count, like);
        self.state.layout.count = count;
        self.active = active;
        for v in self.views.iter_mut().skip(was) {
            v.reset();
        }
        self.views.iter_mut().for_each(|v| v.dirty = true);
        self.selected = None;
        self.pending.clear();
    }

    fn setup_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button(format!("{}  Apply my daily setup", icon::MAGIC_WAND)).on_hover_text("MA cross, RSI, Smart Money Concepts, Fibonacci and pivot levels in one tap").clicked() {
            self.state.apply_setup(self.active);
            self.views.iter_mut().for_each(|v| v.dirty = true);
            ui.close();
        }
        ui.separator();
        if ui.button(format!("{}  Colours", icon::PALETTE)).on_hover_text("Candles, background, lines: your own colours, saved by name").clicked() {
            self.colours_open = true;
            ui.close();
        }
        if ui.button(format!("{}  Edit levels", icon::RULER)).on_hover_text("Type your own support, pivot and resistance prices").clicked() {
            self.show_levels();
            ui.close();
        }
    }

    /// The window for levels typed by hand, for the active chart's symbol.
    fn show_levels(&mut self) {
        let set = self.state.levels.get(&drawing_key(&self.state.layout.panes[self.active].symbol)).copied().unwrap_or_default();
        self.level_text = set.map(|v| if v > 0.0 { v.to_string() } else { String::new() });
        self.levels_open = true;
    }

    fn tool_bar(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let flat = ui.available_width() > ui.available_height();
        let scroll = if flat { egui::ScrollArea::horizontal() } else { egui::ScrollArea::vertical() };
        scroll.show(ui, |ui| {
            let line = if flat { egui::Layout::left_to_right(Align::Center) } else { egui::Layout::top_down(Align::Center) };
            ui.with_layout(line, |ui| {
                self.tools_head(ui, pal, flat);
                if tool_button(ui, pal, icon::CURSOR, "Cursor (Esc)", self.tool.is_none()) {
                    self.tool = None;
                    self.pending.clear();
                }
                let groups: [(&str, &str, &[Tool]); 6] = [
                    (icon::LINE_SEGMENT, "Lines", &[Tool::Trend, Tool::Ray, Tool::Extended, Tool::Arrow, Tool::HLine, Tool::HRay, Tool::VLine, Tool::Cross]),
                    (icon::GIT_FORK, "Channels", &[Tool::Channel, Tool::Pitchfork]),
                    (icon::CHART_BAR_HORIZONTAL, "Fibonacci", &[Tool::FibRetracement, Tool::FibExtension, Tool::FibFan, Tool::FibTimeZones]),
                    (icon::RECTANGLE, "Shapes", &[Tool::Rect, Tool::Highlight, Tool::Ellipse, Tool::Triangle, Tool::Brush]),
                    (icon::TEXT_T, "Labels", &[Tool::Text, Tool::PriceLabel]),
                    (icon::RULER, "Measure", &[Tool::Measure]),
                ];
                for (g, (glyph, title, tools)) in groups.into_iter().enumerate() {
                    // The group's button is the tool last used from it: one press picks it.
                    let slot = egui::Id::unique(("tool-group", g));
                    let last: Tool = ui.ctx().data(|d| d.get_temp(slot)).unwrap_or(tools[0]);
                    let on = self.tool.is_some_and(|t| tools.contains(&t));
                    let shown = if on { self.tool.unwrap_or(last) } else { last };
                    let face = if tools.len() == 1 { glyph } else { tool_glyph(shown) };
                    let lit = motion::lit(ui, on);
                    let text = RichText::new(face).size(18.0).color(pal.mute.lerp_to_gamma(pal.on, lit));
                    let mut b = egui::Button::new(text).min_size(if kit::finger() { vec2(44.0, 44.0) } else { vec2(32.0, 28.0) });
                    if lit > 0.0 {
                        b = b.fill(pal.accent.gamma_multiply(lit));
                    }
                    let tip = format!("{title}: {}", shown.name());
                    let res = named(ui.add(b).on_hover_text(&tip), &tip);
                    let mut picked = res.clicked().then_some(shown);
                    if tools.len() > 1 {
                        let more = egui::Button::new(RichText::new(if flat { icon::CARET_DOWN } else { icon::CARET_RIGHT }).size(9.0).color(pal.mute)).min_size(match (flat, kit::finger()) {
                            (true, false) => vec2(24.0, 28.0),
                            (false, false) => vec2(32.0, 24.0),
                            (true, true) => vec2(32.0, 44.0),
                            (false, true) => vec2(44.0, 32.0),
                        });
                        let more = if kit::finger() { more } else { more.small() };
                        let all = format!("All {}", title.to_lowercase());
                        let more = named(ui.add(more).on_hover_text(&all), &all);
                        egui::Popup::menu(&more).align(if flat { egui::RectAlign::BOTTOM_START } else { egui::RectAlign::RIGHT_START }).show(|ui| {
                            for &t in tools {
                                if ui.selectable_label(self.tool == Some(t), format!("{}   {}", tool_glyph(t), t.name())).clicked() {
                                    picked = Some(t);
                                }
                            }
                        });
                    }
                    if let Some(t) = picked {
                        ui.ctx().data_mut(|d| d.insert_temp(slot, t));
                        self.tool = Some(t);
                        self.pending.clear();
                        self.selected = None;
                    }
                }
                ui.separator();
                if tool_button(ui, pal, icon::MAGNET, "Snap to candle prices", self.magnet) {
                    self.magnet = !self.magnet;
                }
                let key = drawing_key(&self.state.layout.panes[self.active].symbol);
                if tool_button(ui, pal, icon::ERASER, "Delete selected drawing (Del)", false) {
                    self.delete_selected();
                }
                if tool_button(ui, pal, icon::TRASH, "Delete all drawings on this symbol", false) {
                    if let Some(list) = self.state.drawings.remove(&key).filter(|l| !l.is_empty()) {
                        self.wiped = Some((key, list, Instant::now()));
                    }
                    self.selected = None;
                }
            });
        });
    }

    fn delete_selected(&mut self) {
        let key = drawing_key(&self.state.layout.panes[self.active].symbol);
        if let (Some(i), Some(list)) = (self.selected.take(), self.state.drawings.get_mut(&key)) {
            if i < list.len() {
                list.remove(i);
            }
        }
    }

    /// Gold, bitcoin and oil, under the names this broker gives them.
    pub(super) fn locked(&self) -> Vec<Symbol> {
        self.top.clone()
    }

    /// The pinned symbols: the person's own, or gold, bitcoin and US oil.
    pub(super) fn pins(&self) -> Vec<Symbol> {
        self.state.pins.clone().unwrap_or_else(|| self.locked())
    }

    /// All the watchlist holds, the three that are always watched with it.
    fn watched(&self) -> Vec<Symbol> {
        let mut all = self.locked();
        let rest: Vec<Symbol> = self.state.watch.iter().filter(|s| !all.contains(s)).cloned().collect();
        all.extend(rest);
        all
    }

    fn watch_lines(&self) -> Vec<Line> {
        openview::watch::lines(&self.watched(), &self.pins(), &self.state.folders)
    }

    /// The market watch as listed, without the folders' heads and what a shut one hides.
    pub(super) fn watch_rows(&self) -> Vec<Symbol> {
        self.watch_lines().into_iter().filter_map(|l| if let Line::Row(s, _) = l { Some(s) } else { None }).collect()
    }

    fn pin(&mut self, s: &Symbol) {
        let mut pins = self.pins();
        match pins.iter().position(|p| p == s) {
            Some(at) => _ = pins.remove(at),
            None => pins.push(s.clone()),
        }
        self.state.pins = Some(pins);
    }

    fn move_watched(&mut self, held: &Symbol, spot: &Spot) {
        // The three are not in the person's own list until they are moved.
        if !self.state.watch.contains(held) {
            self.state.watch.push(held.clone());
        }
        let before = self.pins();
        let mut pins = before.clone();
        openview::watch::drop(held, spot, &mut self.state.watch, &mut pins, &mut self.state.folders);
        if pins != before {
            self.state.pins = Some(pins);
        }
    }

    /// A folder's head: its name, pressed to open or shut; renamed or deleted from its menu.
    fn folder_head(&mut self, ui: &mut egui::Ui, pal: Palette, k: usize, held: bool) -> Rect {
        let Some(f) = self.state.folders.get(k) else { return Rect::NOTHING };
        let (name, shut, count) = (f.name.clone(), f.shut, f.symbols.len());
        let tall = if kit::finger() { 40.0 } else { 26.0 };
        let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::click());
        if held && ui.rect_contains_pointer(r) {
            ui.painter().rect_stroke(r, 4.0, Stroke::new(1.5, pal.accent), egui::StrokeKind::Inside);
        }
        let caret = if shut { icon::CARET_RIGHT } else { icon::CARET_DOWN };
        ui.painter().text(r.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, format!("{caret}  {}  {name}", icon::FOLDER), bold(12.0), pal.ink);
        ui.painter().text(r.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, count.to_string(), theme::ui_font(11.5), pal.mute);
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Folder {name}")));
        if res.clicked() {
            self.state.folders[k].shut = !shut;
        }
        res.context_menu(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.state.folders[k].name).desired_width(140.0));
            if ui.button(format!("{}  Delete folder", icon::TRASH)).on_hover_text("Its symbols stay in the list").clicked() {
                self.state.folders.remove(k);
                ui.close();
            }
        });
        r
    }

    /// Whether this symbol's market looks closed. Binance never does, and while MetaTrader is not
    /// connected nothing is claimed.
    fn market_closed(&self, s: &Symbol, path: &str) -> bool {
        if s.src != Source::Mt5 || !self.status.get(&src_id(s.src)).is_some_and(|x| x.0) {
            return false;
        }
        let Some(first) = self.first_quote.get(s) else { return false };
        // A broker's bitcoin trades through the weekend, whatever folder it sits in.
        let crypto = symbols::kind(s, path) == symbols::Kind::Crypto || s.name.starts_with("BTC");
        let weekend = !crypto && openview::core::weekend(chrono::Utc::now().timestamp());
        openview::core::market_closed(weekend, self.ticks.get(s).map(|t| t.0.elapsed().as_secs()), first.elapsed().as_secs())
    }

    fn watchlist(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let mut pick = None;
        let mut remove = None;
        let mut moved: Option<Spot> = None;
        let mut pinned = None;
        let mut into = None;
        let current = self.state.layout.panes[self.active].symbol.clone();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let pins = self.pins();
            let lines = self.watch_lines();
            let last_pin = lines.iter().take_while(|l| matches!(l, Line::Row(s, None) if pins.contains(s))).count().checked_sub(1);
            let top = ui.cursor().top();
            for (i, line) in lines.iter().enumerate() {
                let (s, folder) = match line {
                    Line::Row(s, folder) => (s, *folder),
                    Line::Head(k) => {
                        let holding = ui.ctx().data(|d| d.get_temp::<Symbol>(egui::Id::unique("watch-drag"))).is_some();
                        let r = self.folder_head(ui, pal, *k, holding);
                        if holding && ui.rect_contains_pointer(r) {
                            into = Some(*k);
                        }
                        continue;
                    }
                };
                // Bitcoin is watched before its first price arrives.
                if !self.available(s) {
                    continue;
                }
                let path = self.path_of(s).to_string();
                let is_pinned = pins.contains(s);
                let indent = if folder.is_some() { 14.0 } else { 0.0 };
                let closing = self.leaving.as_ref().filter(|l| l.0 == *s).map_or(0.0, |l| motion::entered(ui.ctx(), l.1.elapsed().as_secs_f32(), motion::CLOSE));
                if closing >= 1.0 {
                    remove = Some(s.clone());
                }
                let tall = if kit::finger() { 44.0 } else { 38.0 };
                let (slot, res) = ui.allocate_exact_size(vec2(ui.available_width(), tall * (1.0 - closing)), Sense::click_and_drag());
                if res.drag_started() {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("watch-drag"), s.clone()));
                }
                let held: Option<Symbol> = ui.ctx().data(|d| d.get_temp(egui::Id::unique("watch-drag")));
                if let Some(held) = &held {
                    // The row under the pointer is where the held one goes.
                    if held != s && ui.rect_contains_pointer(slot) {
                        // Above the middle of the very first row is the top: that pins.
                        let first = slot.top() <= top + 1.0 && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| p.y < slot.center().y);
                        moved = Some(if first { Spot::Top } else { Spot::Before(s.clone()) });
                    }
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                let me = held.as_ref() == Some(s);
                // Where the row is drawn glides to its slot; the held one follows the pointer.
                let top = slot.top() - ui.min_rect().top();
                let pointer = ui.input(|i| i.pointer.interact_pos()).filter(|_| me);
                let target = pointer.map_or(top, |p| p.y - ui.min_rect().top() - tall / 2.0);
                let at = motion::follow(ui.ctx(), egui::Id::unique(("watch-y", s)), target.into(), if me { 30.0 } else { 14.0 }) as f32;
                let lift = motion::presence(ui.ctx(), egui::Id::unique(("watch-lift", s)), me);
                let grow = 1.0 + 0.05 * lift;
                let rect = Rect::from_center_size(pos2(slot.center().x + indent / 2.0, ui.min_rect().top() + at + slot.height() / 2.0), (slot.size() - vec2(indent, 0.0)) * grow);
                // The held row is painted over its neighbours and may spill a little.
                let mut p = if lift > 0.0 {
                    ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::unique("watch-held"))).with_clip_rect(ui.clip_rect().expand(10.0))
                } else {
                    ui.painter().with_clip_rect(ui.clip_rect())
                };
                p.multiply_opacity(1.0 - closing);
                if lift > 0.0 {
                    let shadow = egui::Shadow { offset: [0, (6.0 * lift) as i8], blur: (16.0 * lift) as u8, spread: 0, color: Color32::from_black_alpha((110.0 * lift) as u8) };
                    p.add(shadow.as_shape(rect, 8.0));
                    p.rect_filled(rect, 8.0, pal.panel2);
                }
                let over = motion::hover(&res);
                if *s == current {
                    p.rect_filled(rect, 4.0, pal.panel2);
                } else if over > 0.0 {
                    p.rect_filled(rect, 4.0, pal.panel2.gamma_multiply(0.6 * over));
                }
                if let Some(&(at, up)) = self.ticks.get(s) {
                    let fade = 1.0 - motion::faded(ui.ctx(), at.elapsed().as_secs_f32(), 0.9);
                    let color = if up { pal.up } else { pal.down };
                    p.rect_filled(rect.shrink2(vec2(2.0, 3.0)), 4.0, color.gamma_multiply(0.22 * fade));
                }
                self.marks.paint(&p, rect.left_center() + vec2(16.0, 0.0), s, &path);
                // The name and the line under it stop short of the figures at the right.
                let quote = self.quotes.get(s).copied();
                let figure = |text: String, size: f32| p.layout_no_wrap(text, mono(size), pal.ink).size().x;
                let (last_wide, change_wide) = match quote {
                    Some((last, change)) => (figure(price(last), 12.5 * grow), if self.state.watch_change { figure(format!("{change:+.2}%"), 11.0 * grow) } else { 0.0 }),
                    None => (figure("no data".into(), 12.0), 0.0),
                };
                let cut = |text: String, font: egui::FontId, color: Color32, right: f32| {
                    let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
                    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 32.0 - right - 14.0).max(0.0));
                    p.layout_job(job)
                };
                p.galley(rect.left_top() + vec2(32.0, 5.0), cut(s.name.clone(), bold(13.0 * grow), pal.ink, last_wide), pal.ink);
                let closed = self.market_closed(s, &path);
                let note = if closed { "Market closed" } else { src_name(s.src) };
                let under = note.to_string();
                // Amber dark enough to read on a light theme.
                let amber = if self.state.dark { Color32::from_rgb(245, 158, 11) } else { Color32::from_rgb(180, 83, 9) };
                let color = if closed { amber } else { pal.mute };
                let under = cut(under, theme::ui_font(11.5 * grow), color, change_wide);
                p.galley(rect.left_bottom() + vec2(32.0, -4.0 - under.size().y), under, color);
                // A line under the pinned ones.
                if last_pin == Some(i) && i + 1 < lines.len() {
                    p.hline(rect.x_range().shrink(8.0), rect.bottom(), Stroke::new(1.0, pal.mute.gamma_multiply(0.35)));
                }
                match self.quotes.get(s) {
                    Some(&(last, change)) => {
                        let color = if change >= 0.0 { pal.up } else { pal.down };
                        p.text(rect.right_top() + vec2(-8.0, 5.0), Align2::RIGHT_TOP, price(last), mono(12.5 * grow), if closed { pal.mute } else { pal.ink });
                        if self.state.watch_change {
                            p.text(rect.right_bottom() + vec2(-8.0, -4.0), Align2::RIGHT_BOTTOM, format!("{change:+.2}%"), mono(11.0 * grow), color);
                        }
                    }
                    None => {
                        p.text(rect.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, "no data", theme::ui_font(12.0), pal.mute);
                    }
                }
                if me {
                    p.rect_stroke(rect, 8.0, Stroke::new(1.5, pal.accent), egui::StrokeKind::Inside);
                }
                res.widget_info(|| {
                    let quote = self.quotes.get(s).map_or_else(|| "no data".to_string(), |&(last, change)| format!("{}, {change:+.2}%", price(last)));
                    let shut = if closed { ", market closed" } else { "" };
                    egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {quote}{shut}", s.name))
                });
                // The pin: always on a pinned row and under a finger, else under the pointer.
                let mut on_pin = false;
                if !me && (is_pinned || kit::finger() || ui.rect_contains_pointer(slot)) {
                    let side = if kit::finger() { 40.0 } else { 22.0 };
                    let r = Rect::from_center_size(rect.center() + vec2(8.0, 0.0), vec2(side, side));
                    let pin = ui.interact(r, egui::Id::unique(("watch-pin", s)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let ink = if is_pinned { pal.accent } else { pal.mute.gamma_multiply(0.7) };
                    p.text(r.center(), Align2::CENTER_CENTER, icon::PUSH_PIN, theme::ui_font(13.0), ink);
                    let what = if is_pinned { "Unpin" } else { "Pin to the top" };
                    pin.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{what} {}", s.name)));
                    on_pin = pin.hovered();
                    if pin.on_hover_text(what).clicked() {
                        pinned = Some(s.clone());
                    }
                }
                if res.clicked() && !on_pin {
                    pick = Some(s.clone());
                }
                res.context_menu(|ui| {
                    let what = if is_pinned { "Unpin" } else { "Pin to the top" };
                    if ui.button(format!("{}  {what}", icon::PUSH_PIN)).clicked() {
                        pinned = Some(s.clone());
                        ui.close();
                    }
                    for (k, f) in self.state.folders.iter().enumerate().filter(|f| Some(f.0) != folder) {
                        if ui.button(format!("{}  Move to {}", icon::FOLDER, f.name)).clicked() {
                            into = Some(k);
                            moved = Some(Spot::Into(k));
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("watch-move"), s.clone()));
                            ui.close();
                        }
                    }
                    if ui.button(format!("{}  Remove", icon::TRASH)).clicked() {
                        self.leaving = Some((s.clone(), Instant::now()));
                        ui.close();
                    }
                });
            }
        });
        if let Some(s) = pick {
            self.set_symbol(s);
        }
        if let Some(s) = pinned {
            self.pin(&s);
        }
        // Over a row it moves at once; into a folder, when it is let go there or picked from
        // the menu.
        let held: Option<Symbol> = ui.ctx().data(|d| d.get_temp(egui::Id::unique("watch-drag")));
        let from_menu: Option<Symbol> = ui.ctx().data(|d| d.get_temp(egui::Id::unique("watch-move")));
        ui.ctx().data_mut(|d| d.remove::<Symbol>(egui::Id::unique("watch-move")));
        if let (Some(s), Some(spot)) = (from_menu, &moved) {
            self.move_watched(&s, spot);
        } else if let Some(s) = held {
            if let Some(k) = into.filter(|_| ui.input(|i| i.pointer.any_released())) {
                self.move_watched(&s, &Spot::Into(k));
            } else if let Some(spot) = moved {
                self.move_watched(&s, &spot);
            }
        }
        if ui.input(|i| !i.pointer.any_down()) {
            ui.ctx().data_mut(|d| d.remove::<Symbol>(egui::Id::unique("watch-drag")));
        }
        if let Some(gone) = remove {
            self.state.watch.retain(|s| *s != gone);
            if let Some(pins) = &mut self.state.pins {
                pins.retain(|s| *s != gone);
            }
            self.state.folders.iter_mut().for_each(|f| f.symbols.retain(|s| *s != gone));
            if gone.src == Source::Mt5 {
                // The list mirrors MetaTrader's Market Watch, so it goes there too.
                self.feeds.select(&gone.name, false);
            }
            self.leaving = None;
        }
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            self.connection(ui, pal);
            let waiting = self.state.alerts.iter().filter(|a| !a.fired).count();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // A narrow phone needs the room for Alerts more than for the clock.
                let wide = ui.ctx().content_rect().width();
                if wide >= 400.0 {
                    ui.add_space(4.0);
                    ui.label(RichText::new(concat!("OpenView ", env!("CARGO_PKG_VERSION"))).size(11.0).color(pal.mute.gamma_multiply(0.8)));
                }
                if wide >= 520.0 {
                    ui.label(RichText::new(chrono::Local::now().format("%H:%M:%S  UTC%:z").to_string()).font(mono(12.0)).color(pal.mute));
                }
                if kit::phone(ui.ctx()) {
                    self.alerts_menu(ui, waiting);
                    let lock = egui::Button::new(RichText::new(icon::LOCK_SIMPLE).size(15.0)).min_size(vec2(44.0, 0.0));
                    if named(ui.add(lock).on_hover_text("Lock"), "Lock OpenView").clicked() {
                        if self.guard.on() {
                            self.ask_unlock();
                        } else {
                            self.press_lock(&ctx);
                        }
                    }
                    return;
                }
                // Shown while only trading is locked, the same button opens it again.
                let shut = self.guard.on();
                let (face, tip) = if shut { ("Unlock", "Trading is locked: type the PIN to open it") } else { ("Lock", "Child lock: what it holds is chosen in Settings") };
                if ui.button(RichText::new(format!("{}  {face}", icon::LOCK_SIMPLE)).size(12.0)).on_hover_text(tip).clicked() {
                    if shut {
                        self.ask_unlock();
                    } else {
                        self.press_lock(&ctx);
                    }
                }
                let trading = self.state.agent_control && self.trade.prefs.agent_trade;
                let label = if trading { "Agent can trade" } else if self.state.agent_control { "Agent on" } else { "Agent" };
                let color = if trading { theme::SELL } else if self.state.agent_control { pal.accent } else { pal.mute };
                if ui.button(RichText::new(format!("{}  {label}", icon::ROBOT)).size(12.0).color(color)).on_hover_text("Let an agent control the app, and see what it did").clicked() {
                    self.agent_open = !self.agent_open;
                }
            });
        });
    }

    /// The update notice, then each data source and whether it is connected.
    fn connection(&mut self, ui: &mut egui::Ui, pal: Palette) {
        self.update_chip(ui);
        for (src, (ok, text)) in &self.status {
            let off = self.mt5_off().filter(|_| *src == src_id(Source::Mt5));
            let name = if *src == src_id(Source::Binance) { src_name(Source::Binance) } else { "MT5" };
            // Long errors show what happened and the code; hovering gives the fix.
            let short: String = match (text.split_once(" Fix: "), text.rsplit_once(" [")) {
                (Some((what, _)), Some((_, code))) => format!("{} [{code}", what.split(" (").next().unwrap_or(what)),
                _ => text.chars().take(60).collect(),
            };
            // A phone has room for the source's name only; a hold shows the rest.
            let narrow = off == Some("off") || ui.ctx().content_rect().width() < 900.0;
            // A dot and the name while all is well; words and colour only on trouble.
            let off_by_choice = off == Some("off");
            let trouble = !*ok && !off_by_choice;
            let line = match off {
                Some(off) if trouble && !narrow => format!("{name}: {short}, {off}"),
                Some(off) => format!("{name} {off}"),
                None if trouble && !narrow => format!("{name}: {short}"),
                None => name.to_string(),
            };
            let text = if off.is_some() { &format!("{text}\nSwitched in Settings, MetaTrader.") } else { text };
            source_dot(ui, pal, name, &line, trouble, off_by_choice).on_hover_text(text);
        }
    }

    /// The waiting and reached alerts, each with its delete button.
    fn alerts_menu(&mut self, ui: &mut egui::Ui, waiting: usize) {
        ui.menu_button(RichText::new(format!("{} Alerts {waiting}", icon::BELL)).size(12.0), |ui| self.alerts_list(ui));
    }

    /// The same list, as Settings, Alerts shows it.
    pub(crate) fn alerts_list(&mut self, ui: &mut egui::Ui) {
        if ui.button(format!("{}  New price alert", icon::PLUS)).clicked() {
            self.alert_open = true;
            let key = self.key(self.active);
            self.alert_price = self.bars.get(&key).and_then(|b| b.last()).map(|b| price(b.c)).unwrap_or_default();
            ui.close();
        }
        if self.state.alerts.is_empty() {
            ui.label(if phone::compact(ui.ctx()) { "No alerts. Hold on the chart to set one." } else { "No alerts yet." });
        }
        let mut remove = None;
        let high = ui.ctx().content_rect().height() - 100.0;
        egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high).show(ui, |ui| {
            let key = |a: &Alert| {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (&a.symbol, a.price.to_bits(), a.above).hash(&mut h);
                h.finish()
            };
            let tall = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
            let moves = motion::Rows::new(ui, "alerts", &self.state.alerts.iter().map(key).collect::<Vec<_>>(), tall);
            for (i, a) in self.state.alerts.iter().enumerate() {
                moves.show(ui, key(a), |ui| ui.horizontal(|ui| {
                    let state = if a.fired { "reached" } else if a.above { "rises to" } else { "falls to" };
                    let path = if a.symbol.src == Source::Mt5 { self.trade.specs.get(&a.symbol.name).map_or("", |x| x.path.as_str()) } else { "" };
                    self.marks.inline(ui, &a.symbol, path);
                    ui.label(format!("{} {state} {}", a.symbol.name, price(a.price)));
                    let bin = if kit::finger() { egui::Button::new(icon::TRASH).min_size(vec2(44.0, 44.0)) } else { egui::Button::new(icon::TRASH).small() };
                    if ui.add(bin).on_hover_text("Delete this alert").clicked() {
                        remove = Some(i);
                    }
                }));
            }
            moves.end(ui);
        });
        if let Some(i) = remove {
            self.state.alerts.remove(i);
        }
    }

    fn indicator_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(t) = dialog_open(ctx, "indicators", self.indicators_open) else { return };
        let mut open = true;
        let edit: Option<usize> = None;
        let screen = ctx.content_rect().size();
        // A large landscape screen: what the indicator under the pointer is, beside the list.
        let beside = screen.x >= 1000.0 && !kit::phone(ctx) && !kit::short(ctx);
        dialog(ctx, "Indicators", "indicators", t, &mut open, |ui| {
            let width = if beside { (screen.x - 80.0).min(1100.0) } else { (screen.x - 40.0).min(680.0) };
            ui.set_width(width);
            ui.add(egui::TextEdit::singleline(&mut self.query).hint_text(format!("{}  Search {} indicators", icon::MAGNIFYING_GLASS, ALL.len())).margin(8).desired_width(f32::INFINITY));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(format!("{}  Paste a Pine Script", icon::CODE)).on_hover_text("Add a TradingView indicator").clicked() {
                    self.pine = Some(pine_editor::Editor::default());
                }
                let mine: Vec<String> = self.state.custom.iter().filter(|c| c.pine.is_some()).map(|c| c.name.clone()).collect();
                for name in mine {
                    let res = ui.button(format!("{}  {name}", icon::SCROLL)).on_hover_text("Press to add to the chart; right click to edit or delete");
                    if res.clicked() {
                        self.add_script(&name);
                    }
                    res.context_menu(|ui| {
                        if ui.button(format!("{}  Edit", icon::PENCIL_SIMPLE)).clicked() {
                            let code = self.state.custom.iter().find(|c| c.name == name).and_then(|c| c.pine.clone()).unwrap_or_default();
                            self.pine = Some(pine_editor::Editor { old: Some(name.clone()), name: name.clone(), code, error: String::new() });
                        }
                        if ui.button(format!("{}  Delete", icon::TRASH)).clicked() {
                            self.delete_script(&name);
                        }
                    });
                }
            });
            let mut groups: Vec<&str> = ALL.iter().filter(|i| !self.state.archived(i.id)).map(|i| i.category).collect();
            groups.sort_unstable();
            groups.dedup();
            let mut cats = vec!["Favorites", "All"];
            cats.extend(groups);
            // The rest, still there to add.
            cats.push("Archive");
            // One height for every group, so the box keeps its size: all rows of "All", or
            // what the screen has.
            let rows = ALL.iter().filter(|i| !self.state.archived(i.id)).count().max(cats.len()) as f32;
            let q = self.query.to_lowercase();
            // Wide enough for "Moving averages".
            let side = 184.0;
            let small = width <= 460.0;
            let (star_size, high) = if small || kit::finger() { (vec2(44.0, 44.0), 44.0) } else { (vec2(24.0, 28.0), 30.0) };
            if small {
                // A phone puts the groups above, so that the names get the full width.
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().interact_size.y = 44.0;
                        ui.spacing_mut().button_padding.x = 14.0;
                        let mut mark = motion::Choice::new(ui);
                        for c in &cats {
                            mark.value(ui, &mut self.category, *c, *c);
                        }
                        mark.end(ui, "indicator-group");
                    });
                });
            }
            let nth = cats.iter().position(|c| *c == self.category).unwrap_or(0);
            let mut tall = (rows * (high + ui.spacing().item_spacing.y)).min(kit::rest(ui));
            if beside {
                // Wide, not tall.
                tall = tall.min((screen.y - 290.0).clamp(240.0, 470.0));
            }
            ui.horizontal_top(|ui| {
                if !small {
                ui.vertical(|ui| {
                    ui.set_width(side);
                    ui.spacing_mut().button_padding = vec2(10.0, 7.0);
                    let mut mark = motion::Choice::new(ui);
                    for c in cats {
                        let count = match c {
                            "Favorites" => self.state.favorites.len(),
                            "All" => ALL.iter().filter(|i| !self.state.archived(i.id)).count(),
                            "Archive" => ALL.iter().filter(|i| self.state.archived(i.id)).count(),
                            c => ALL.iter().filter(|i| i.category == c && !self.state.archived(i.id)).count(),
                        };
                        let glyph = format!("{}  ", match c {
                            "Favorites" => icon::STAR,
                            "All" => icon::SQUARES_FOUR,
                            "Moving averages" => icon::WAVE_SINE,
                            "Trend" => icon::TREND_UP,
                            "Momentum" => icon::LIGHTNING,
                            "Volatility" => icon::WAVEFORM,
                            "Volume" => icon::CHART_BAR,
                            "Statistics" => icon::CHART_SCATTER,
                            "Archive" => icon::ARCHIVE,
                            _ => icon::STACK,
                        });
                        // Each group's icon in its colour, and the picked group's cover too.
                        let tinted = !matches!(c, "Favorites" | "All" | "Archive");
                        let mut job = egui::text::LayoutJob::default();
                        let font = egui::TextStyle::Button.resolve(ui.style());
                        job.append(&glyph, 0.0, egui::TextFormat { font_id: font.clone(), color: if tinted { group_colour(c) } else { pal.mute }, ..Default::default() });
                        job.append(c, 0.0, egui::TextFormat { font_id: font, color: if self.category == c || tinted { pal.ink } else { pal.mute }, ..Default::default() });
                        let chip = egui::Button::new(job).truncate().frame_when_inactive(false).min_size(vec2(side, 28.0)).right_text(RichText::new(count.to_string()).size(12.0).color(pal.mute));
                        if self.category == c {
                            mark.color(if tinted { group_colour(c).gamma_multiply(0.22) } else { pal.panel2 });
                        }
                        let res = ui.add(chip);
                        mark.saw(&res, self.category == c);
                        if res.clicked() {
                            self.category = c;
                        }
                    }
                    mark.end(ui, "indicator-groups");
                });
                // No separator here: a standing one stretches the window to the whole screen.
                ui.add_space(8.0);
                }
                let mut list: Vec<_> = ALL.iter().filter(|i| {
                    let here = match self.category {
                        "All" => !self.state.archived(i.id),
                        "Favorites" => self.state.favorites.iter().any(|f| f == i.id),
                        "Archive" => self.state.archived(i.id),
                        c => i.category == c && !self.state.archived(i.id),
                    };
                    // Typing searches everything.
                    (here || !q.is_empty()) && (i.name.to_lowercase().contains(&q) || i.id.contains(&q))
                }).collect();
                // EMA 9 before EMA 21.
                list.sort_by_key(|i| (i.name.trim_end_matches(|c: char| c.is_ascii_digit()), i.name.len(), i.name));
                let detail = if beside { 360.0 } else { 0.0 };
                let right = ui.available_width() - detail - if beside { 12.0 } else { 0.0 };
                let mut over = None;
                let first = list.first().map(|i| i.id);
                ui.vertical(|ui| {
                ui.set_width(right);
                egui::ScrollArea::vertical().id_salt(("indicators", self.category)).max_height(tall).min_scrolled_height(tall).auto_shrink([false, true]).show(ui, |ui| {
                    let turn = motion::Page::start(ui, "indicator-list", nth);
                    let wide = width > 460.0;
                    if self.category == "Archive" && q.is_empty() {
                        // Folders by group, so that a long Archive can be looked through.
                        let mut folders: std::collections::BTreeMap<&str, Vec<_>> = Default::default();
                        for ind in &list {
                            folders.entry(ind.category).or_default().push(*ind);
                        }
                        for (group, inside) in folders {
                            let head = RichText::new(format!("{}  {group}  {}", icon::FOLDER, inside.len())).font(bold(13.0));
                            egui::CollapsingHeader::new(head).id_salt(("archive", group)).show(ui, |ui| {
                                for ind in inside {
                                    if self.indicator_row(ui, ind, pal, star_size, high, wide) {
                                        over = Some(ind.id);
                                    }
                                }
                            });
                        }
                    } else {
                        for ind in &list {
                            if self.indicator_row(ui, ind, pal, star_size, high, wide) {
                                over = Some(ind.id);
                            }
                        }
                    }
                    if list.is_empty() {
                        ui.label(RichText::new(if q.is_empty() { "Press a star to keep an indicator here." } else { "No indicator matches." }).color(pal.mute));
                    }
                    turn.end(ui);
                });
                });
                if beside {
                    ui.add_space(4.0);
                    // The one last pointed at stays, so that the pointer can travel to it.
                    let slot = egui::Id::unique("indicator-over");
                    if let Some(id) = over {
                        ui.data_mut(|d| d.insert_temp(slot, id));
                    }
                    let shown = ui.data(|d| d.get_temp::<&'static str>(slot)).or(first);
                    ui.allocate_ui_with_layout(vec2(detail, tall), Layout::top_down(Align::LEFT), |ui| {
                        ui.set_width(detail);
                        if let Some(id) = shown {
                            self.indicator_detail(ui, id, pal, tall);
                        }
                    });
                }
            });
        });
        self.indicators_open &= open && self.pine.is_none();
        if edit.is_some() {
            self.editing = edit;
            self.indicators_open = false;
        }
    }

    /// What an indicator is, and how it looks on the active chart's candles.
    fn indicator_detail(&mut self, ui: &mut egui::Ui, id: &str, pal: Palette, high: f32) {
        let Some(ind) = by_id(id) else { return };
        let dark = self.state.dark;
        egui::Frame::new().fill(pal.panel2.gamma_multiply(0.5)).corner_radius(12.0).inner_margin(12).show(ui, |ui| {
            let wide = ui.available_width();
            ui.set_width(wide);
            let top = ui.cursor().top();
            ui.add(egui::Label::new(RichText::new(ind.name).font(bold(16.0))).wrap());
            ui.horizontal(|ui| {
                group_tag(ui, ind.category, dark, false, true, pal);
                ui.label(RichText::new(if ind.overlay { "On the price chart" } else { "In its own pane" }).size(12.0).color(pal.mute));
            });
            if let Some(words) = about_indicator(ind.id) {
                ui.add(egui::Label::new(RichText::new(words).size(13.0)).wrap());
            }
            ui.add_space(4.0);
            let used = ui.cursor().top() - top;
            let (rect, _) = ui.allocate_exact_size(vec2(wide, (high - used - 24.0).max(120.0)), Sense::hover());
            self.indicator_preview(ui, ind, rect);
        });
    }

    fn indicator_preview(&self, ui: &egui::Ui, ind: &openview::indicators::Indicator, rect: Rect) {
        let key = self.key(self.active);
        let all = self.bars.get(&key).map_or(&[][..], Vec::as_slice);
        // Enough history for the long averages to have begun.
        let bars = &all[all.len().saturating_sub(500)..];
        let Some(last) = bars.last() else {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Loading chart", theme::ui_font(12.0), ui.visuals().weak_text_color());
            return;
        };
        // Worked out once for each indicator and candle.
        let slot = egui::Id::unique("indicator-preview");
        let print = (ind.id, key.1, last.t, bars.len(), key.0.name.clone());
        type Kept = (&'static str, usize, i64, usize, String);
        let kept = ui.data(|d| d.get_temp::<(Kept, std::sync::Arc<openview::indicators::Output>)>(slot));
        let out = match kept.filter(|k| k.0 == print) {
            Some(k) => k.1,
            None => {
                let out = std::sync::Arc::new(openview::study::run(&self.state.custom, &Study::standard(ind.id), bars, key.1, &[]));
                ui.data_mut(|d| d.insert_temp(slot, (print, out.clone())));
                out
            }
        };
        let t = motion::presence(ui.ctx(), egui::Id::unique(("indicator-preview", ind.id)), true);
        let mut p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        p.multiply_opacity(t);
        let light = self.styled.0;
        let pal = crate::canvas::paint(&self.state, light).pal;
        let colour = |j: usize| openview::indicators::look(ind.id, j).map_or((pal.series[j % 6], 1.4), |(c, w, _)| (Color32::from_rgb(c[0], c[1], c[2]), w.min(2.6)));
        let kind = self.state.layout.panes[self.active].kind;
        let lines = |m: &symbols::Mini, y: &dyn Fn(f64) -> f32| {
            for (j, plot) in out.plots.iter().enumerate() {
                let (c, w) = colour(j);
                let mut run = Vec::new();
                for (i, v) in plot.values.iter().enumerate().skip(m.from) {
                    if !v.is_finite() {
                        if run.len() > 1 {
                            p.line(std::mem::take(&mut run), Stroke::new(w, c));
                        }
                        run.clear();
                        continue;
                    }
                    let at = pos2(m.x(i), y(*v));
                    match plot.style {
                        openview::indicators::Style::Line => run.push(at),
                        openview::indicators::Style::Histogram => {
                            let half = (m.step() * 0.3).max(1.0);
                            let zero = y(0.0);
                            p.rect_filled(Rect::from_x_y_ranges(at.x - half..=at.x + half, at.y.min(zero)..=at.y.max(zero).max(at.y.min(zero) + 1.0)), 0.0, c.gamma_multiply(0.7));
                        }
                        _ => {
                            p.circle_filled(at, 1.5, c);
                        }
                    }
                }
                if run.len() > 1 {
                    p.line(run, Stroke::new(w, c));
                }
            }
        };
        if ind.overlay {
            let with: Vec<&[f64]> = out.plots.iter().filter(|x| !matches!(x.style, openview::indicators::Style::Histogram)).map(|x| x.values.as_slice()).collect();
            let Some(m) = symbols::mini_chart(&p, rect, &self.state, light, bars, kind, &with) else { return };
            let right = m.x(bars.len() - 1);
            for z in out.zones.iter().chain(&out.marks).filter(|z| z.end.max(z.start) >= m.from) {
                let c = z.color.map_or(if z.bullish { pal.candle[0][0] } else { pal.candle[1][0] }, |c| Color32::from_rgb(c[0], c[1], c[2]));
                let from = m.x(z.start.max(m.from));
                if z.level {
                    p.hline(from..=right, m.y(z.top), Stroke::new(1.0, c));
                } else {
                    let to = m.x(z.end.min(bars.len() - 1)).max(from + 2.0);
                    p.rect_filled(Rect::from_x_y_ranges(from..=to, m.y(z.top)..=m.y(z.bottom)), 0.0, c.gamma_multiply(0.16));
                }
            }
            lines(&m, &|v| m.y(v));
        } else {
            let cut = rect.top() + rect.height() * 0.52;
            let (above, below) = (Rect::from_min_max(rect.min, pos2(rect.right(), cut - 3.0)), Rect::from_min_max(pos2(rect.left(), cut + 3.0), rect.max));
            let Some(m) = symbols::mini_chart(&p, above, &self.state, light, bars, ChartType::Line, &[]) else { return };
            p.rect_filled(below, 4.0, pal.panel2.gamma_multiply(0.6));
            let seen = out.plots.iter().flat_map(|x| x.values.iter().skip(m.from)).chain(&out.levels).filter(|v| v.is_finite());
            let (mut low, mut high) = seen.fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(*v), a.1.max(*v)));
            if out.plots.iter().any(|x| matches!(x.style, openview::indicators::Style::Histogram)) {
                (low, high) = (low.min(0.0), high.max(0.0));
            }
            if low > high {
                p.text(below.center(), Align2::CENTER_CENTER, "Needs more candles", theme::ui_font(12.0), pal.mute);
                return;
            }
            let span = (high - low).max(1e-9);
            let y = |v: f64| below.bottom() - 6.0 - ((v - low) / span) as f32 * (below.height() - 12.0);
            for level in &out.levels {
                dashed_level(&p, below, y(*level), pal.mute.gamma_multiply(0.6));
            }
            lines(&m, &y);
        }
    }

    /// One indicator in the list: star, name, group and the Archive button. True while the
    /// pointer or the keyboard is on it.
    fn indicator_row(&mut self, ui: &mut egui::Ui, ind: &openview::indicators::Indicator, pal: Palette, star_size: egui::Vec2, high: f32, wide: bool) -> bool {
        let used = self.state.layout.panes[self.active].studies.iter().any(|s| s.id == ind.id);
        let dark = self.state.dark;
        ui.horizontal(|ui| {
            let favorites = &mut self.state.favorites;
            let starred = favorites.iter().position(|f| f == ind.id);
            let star = RichText::new(icon::STAR).color(if starred.is_some() { Color32::from_rgb(245, 190, 60) } else { pal.mute.gamma_multiply(0.6) });
            if named(ui.add(egui::Button::new(star).frame(false).min_size(star_size)).on_hover_text("Favorite"), &format!("Favorite {}", ind.name)).clicked() {
                match starred {
                    Some(at) => _ = favorites.remove(at),
                    None => favorites.push(ind.id.to_string()),
                }
            }
            kind_icon(ui, ind);
            // From the right edge: the Archive button, the group, then the name in what is left.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let away = self.state.archived(ind.id);
                let (glyph, tip) = if away { (icon::TRAY_ARROW_UP, "Take out of the Archive") } else { (icon::ARCHIVE, "Move to the Archive") };
                let button = egui::Button::new(RichText::new(glyph).color(pal.mute.gamma_multiply(0.7))).frame(false).min_size(star_size);
                if named(ui.add(button).on_hover_text(tip), &format!("{tip}: {}", ind.name)).clicked() {
                    self.state.set_archived(ind.id, !away);
                }
                group_tag(ui, ind.category, dark, used, wide, pal);
                let room = vec2(ui.available_width().max(80.0), high);
                let row = egui::Button::new(ind.name).frame_when_inactive(false).truncate().min_size(room).right_text("");
                // A chart takes any number of indicators.
                let res = ui.add_sized(room, row);
                if res.clicked() {
                    // The ready-made averages are chosen by their length: nothing to ask.
                    let ready = matches!(ind.id, "ema9" | "ema21" | "ema34" | "ema90");
                    self.add_study(Study::standard(ind.id), !ready && (!ind.params.is_empty() || openview::indicators::specs(ind.id).is_some()));
                }
                res.hovered() || res.has_focus()
            })
            .inner
        })
        .inner
    }

    /// Puts an indicator on the active chart. One with inputs shows them first, and is on
    /// the chart only once they are taken.
    pub(super) fn add_study(&mut self, mut study: Study, ask: bool) {
        self.views[self.active].dirty = true;
        let studies = &mut self.state.layout.panes[self.active].studies;
        if ask {
            study.off = true;
            self.adding = Some((self.active, studies.len()));
            self.editing = Some(studies.len());
            self.editing_tab = 0;
            self.indicators_open = false;
        }
        studies.push(study);
    }

    /// Inputs closed without Add: the indicator goes again.
    fn drop_unadded(&mut self) {
        let Some((pane, k)) = self.adding.filter(|a| self.editing != Some(a.1) || self.active != a.0) else { return };
        let studies = &mut self.state.layout.panes[pane].studies;
        if studies.get(k).is_some_and(|s| s.off) {
            studies.remove(k);
            self.views[pane].dirty = true;
        }
        self.adding = None;
        if self.editing == Some(k) {
            self.editing = None;
        }
    }

    /// An indicator's Inputs, Style and Visibility, as on TradingView.
    fn settings_window(&mut self, ctx: &egui::Context) {
        self.drop_unadded();
        let Some(t) = dialog_open(ctx, "settings", self.editing.is_some()) else { return };
        self.editing_last = self.editing.unwrap_or(self.editing_last);
        let i = self.editing_last;
        let mut open = true;
        let pal = theme::blend(if self.state.dark { 0.0 } else { 1.0 });
        let custom = &self.state.custom;
        // Pivot levels name their three looks; other boxes are rising or falling.
        let rows: &[&str] = if self.state.layout.panes[self.active].studies.get(i).is_some_and(|s| s.id == "sr") { &["Support", "Resistance", "Pivot point"] } else { &["Rising boxes", "Falling boxes"] };
        let mut own_levels = false;
        let plots: Vec<&str> = self.views[self.active].studies.get(i).map(|o| o.plots.iter().map(|p| p.name).collect()).unwrap_or_default();
        let guides: Vec<f64> = self.views[self.active].studies.get(i).map(|o| o.levels.clone()).unwrap_or_default();
        let boxes = self.views[self.active].studies.get(i).is_some_and(|o| !o.zones.is_empty());
        let studies = &mut self.state.layout.panes[self.active].studies;
        let Some(study) = studies.get_mut(i) else {
            self.editing = None;
            return;
        };
        let def = by_id(&study.id);
        let title = match def {
            Some(d) => d.name.to_string(),
            None => match openview::custom::info(custom, &study.id) {
                Some((name, _)) => name.to_string(),
                None => {
                    self.editing = None;
                    return;
                }
            },
        };
        let before = study.clone();
        let adding = self.adding == Some((self.active, i));
        let title = if adding { format!("Add {title}") } else { title };
        let (mut add, mut cancel) = (false, false);
        let tab = &mut self.editing_tab;
        let script = study.id.strip_prefix("custom:").and_then(|n| custom.iter().find(|c| c.name == n)).and_then(|c| c.pine.as_deref());
        // Reading a script's inputs means running it, so do that once per script.
        let inputs: Vec<(String, f64)> = script.map_or_else(Vec::new, |src| {
            let slot = egui::Id::unique(("pine-inputs", src));
            ctx.data(|d| d.get_temp(slot)).unwrap_or_else(|| {
                let found = openview::pine::check(src, &openview::custom::libraries(custom)).map(|m| m.inputs).unwrap_or_default();
                ctx.data_mut(|d| d.insert_temp(slot, found.clone()));
                found
            })
        });
        dialog(ctx, &title, "settings", t, &mut open, |ui| {
            let specs = def.and_then(|d| openview::indicators::specs(d.id));
            // Long lists of settings take two columns where there is room.
            let columns = if specs.is_some_and(|s| s.len() > 20) && kit::free(ui.ctx()).width() >= 1400.0 { 2 } else { 1 };
            kit::width(ui, if columns == 2 { 900.0 } else if specs.is_some() { 460.0 } else { 420.0 });
            // Nothing to style: the colours are among the inputs, as on TradingView.
            let styled = !plots.is_empty() || boxes || !guides.is_empty() || study.levels.is_some();
            if !styled && *tab == 1 {
                *tab = 0;
            }
            let tabs = [format!("{}  Inputs", icon::SLIDERS_HORIZONTAL), format!("{}  Style", icon::PAINT_BRUSH), format!("{}  Visibility", icon::EYE)];
            // Before it is added there are only its inputs.
            if !adding {
                if styled {
                    kit::seg(ui, tab, &[(0, &tabs[0]), (1, &tabs[1]), (2, &tabs[2])]);
                } else {
                    kit::seg(ui, tab, &[(0, &tabs[0]), (2, &tabs[2])]);
                }
                ui.add_space(8.0);
            }
            let label = |ui: &mut egui::Ui, name: &str| input_name(ui, 190.0, name);
            // Under the list: a line and the reset button.
            let tall = kit::rest(ui) - 56.0;
            egui::ScrollArea::vertical().id_salt(("study", *tab)).max_height(tall).min_scrolled_height(tall).show(ui, |ui| motion::page(ui, "study-page", *tab as usize, |ui| match *tab {
                0 => {
                    if !inputs.is_empty() {
                        for k in study.params.len()..inputs.len() {
                            study.params.push(inputs[k].1);
                        }
                        for (k, (name, _)) in inputs.iter().enumerate() {
                            ui.horizontal(|ui| {
                                label(ui, name);
                                ui.add(egui::DragValue::new(&mut study.params[k]).speed(0.2));
                            });
                        }
                    }
                    if let Some(specs) = specs {
                        typed_inputs(ui, specs, &mut study.params, if *tab == 0 { columns } else { 1 });
                    }
                    if let Some(def) = def.filter(|_| specs.is_none()) {
                        study.params.resize(def.params.len(), 0.0);
                        for (k, (name, default)) in def.params.iter().enumerate() {
                            if study.params[k] <= 0.0 {
                                study.params[k] = *default;
                            }
                            ui.horizontal(|ui| {
                                label(ui, name);
                                if def.id == "sr" && *name == "Timeframe" {
                                    // The pivots stay on this timeframe's numbers on every chart.
                                    let at = openview::indicators::structure::PIVOT_LOCKS.iter().find(|l| f64::from(l.0) == study.params[k].round()).map_or("Daily", |l| l.1);
                                    egui::ComboBox::from_id_salt(("lock", k)).selected_text(at).show_ui(ui, |ui| {
                                        for (code, text, _) in openview::indicators::structure::PIVOT_LOCKS {
                                            ui.selectable_value(&mut study.params[k], f64::from(code), text);
                                        }
                                    });
                                } else if def.id == "sr" && *name == "Rounding" {
                                    let at = if study.params[k] < 1.5 { "To cents, like a sheet" } else { "None, like TradingView" };
                                    egui::ComboBox::from_id_salt(("round", k)).selected_text(at).show_ui(ui, |ui| {
                                        ui.selectable_value(&mut study.params[k], 1.0, "To cents, like a sheet");
                                        ui.selectable_value(&mut study.params[k], 2.0, "None, like TradingView");
                                    });
                                } else if def.id == "sr" && (*name == "Names side" || *name == "Names size") {
                                    let options: &[&str] = if *name == "Names side" { &["Right", "Middle", "Left"] } else { &["Small", "Large"] };
                                    let at = (study.params[k] as usize).clamp(1, options.len()) - 1;
                                    egui::ComboBox::from_id_salt(("names", k)).selected_text(options[at]).show_ui(ui, |ui| {
                                        for (j, t) in options.iter().enumerate() {
                                            ui.selectable_value(&mut study.params[k], (j + 1) as f64, *t);
                                        }
                                    });
                                } else if def.id == "sr" && *name == "Levels" {
                                    ui.add(egui::DragValue::new(&mut study.params[k]).range(1.0..=5.0).speed(0.05).custom_formatter(|v, _| format!("R1–R{0:.0} and S1–S{0:.0}", v)));
                                } else if name.starts_with("Show ") {
                                    // Switches: 1 on, 2 off.
                                    let mut on = study.params[k] < 1.5;
                                    if motion::check(ui, &mut on, "").changed() {
                                        study.params[k] = if on { 1.0 } else { 2.0 };
                                    }
                                } else if let Some(options) = match *name {
                                    "Order block filter" => Some(["Atr", "Cumulative mean range"]),
                                    "Order block mitigation" => Some(["High/Low", "Close"]),
                                    _ => None,
                                } {
                                    let at = if study.params[k] < 1.5 { 0 } else { 1 };
                                    egui::ComboBox::from_id_salt(("pick", k)).selected_text(options[at]).show_ui(ui, |ui| {
                                        for (j, t) in options.iter().enumerate() {
                                            ui.selectable_value(&mut study.params[k], (j + 1) as f64, *t);
                                        }
                                    });
                                } else if name.ends_with("MA type") {
                                    const TYPES: [&str; 4] = ["SMA", "EMA", "SMMA (RMA)", "WMA"];
                                    let at = (study.params[k] as usize).clamp(1, 4);
                                    egui::ComboBox::from_id_salt(("ma", k)).selected_text(TYPES[at - 1]).show_ui(ui, |ui| {
                                        for (n, t) in TYPES.iter().enumerate() {
                                            ui.selectable_value(&mut study.params[k], (n + 1) as f64, *t);
                                        }
                                    });
                                } else {
                                    let speed = if default.fract() != 0.0 { 0.01 } else { 0.2 };
                                    ui.add(egui::DragValue::new(&mut study.params[k]).range(0.001..=5000.0).speed(speed));
                                }
                            });
                        }
                        if openview::study::takes_source(def) {
                            ui.horizontal(|ui| {
                                label(ui, "Source");
                                let at = usize::from(study.source).min(6);
                                egui::ComboBox::from_id_salt("source").selected_text(openview::study::SOURCES[at]).show_ui(ui, |ui| {
                                    for (n, t) in openview::study::SOURCES.iter().enumerate() {
                                        ui.selectable_value(&mut study.source, n as u8, *t);
                                    }
                                });
                            });
                        }
                    }
                    if study.id == "sr" {
                        ui.horizontal(|ui| {
                            label(ui, "Yesterday's table");
                            motion::check(ui, &mut self.state.pivot_table, "");
                        });
                        motion::check(ui, &mut self.state.long_levels, "Levels across the whole chart").on_hover_text("Off: they start with their own period");
                        motion::check(ui, &mut self.state.past_levels, "Past levels").on_hover_text("Lines of the periods before");
                        own_levels = ui.button(format!("{}  Type your own levels", icon::RULER)).clicked();
                    }
                    if !plots.is_empty() {
                        ui.horizontal(|ui| {
                            label(ui, "Offset (bars)");
                            ui.add(egui::DragValue::new(&mut study.offset).range(-500..=500).speed(0.2));
                        });
                    }
                }
                1 => {
                    let zones: &[&str] = if boxes { rows } else { &[] };
                    for (j, name) in plots.iter().copied().chain(zones.iter().copied()).enumerate() {
                        if study.styles.len() <= j {
                            study.styles.resize(j + 1, Default::default());
                        }
                        let standard = match j.checked_sub(plots.len()) {
                            Some(0) => pal.up,
                            Some(_) => pal.down,
                            None => pal.series[j % 6],
                        };
                        let width = if j < plots.len() { 1.4 } else { 1.0 };
                        style_row(ui, Some(name), &mut study.styles[j], standard, width);
                    }
                    if !guides.is_empty() || study.levels.is_some() {
                        ui.separator();
                        ui.label("Levels");
                        let mut levels = study.levels.clone().unwrap_or_else(|| guides.clone());
                        study.level_styles.resize(levels.len(), Default::default());
                        let (mut changed, mut gone) = (false, None);
                        for (k, v) in levels.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                changed |= ui.add(egui::DragValue::new(v).speed(0.5)).on_hover_text("Value").changed();
                                if ui.small_button(icon::X).on_hover_text("Remove level").clicked() {
                                    gone = Some(k);
                                }
                                style_row(ui, None, &mut study.level_styles[k], pal.line, 1.0);
                            });
                        }
                        if let Some(k) = gone {
                            levels.remove(k);
                            study.level_styles.remove(k);
                            changed = true;
                        }
                        if levels.len() < 8 && ui.button(format!("{}  Add level", icon::PLUS)).clicked() {
                            levels.push(0.0);
                            study.level_styles.push(Default::default());
                            changed = true;
                        }
                        if changed {
                            study.levels = Some(levels);
                        }
                    }
                }
                _ => {
                    ui.label(RichText::new("Show on these timeframes").size(12.0));
                    ui.horizontal_wrapped(|ui| {
                        for (k, t) in TIMEFRAMES.iter().enumerate() {
                            let mut on = !study.hidden_on(k);
                            if motion::check(ui, &mut on, t.0).changed() {
                                study.hidden_tfs ^= 1 << k;
                            }
                        }
                    });
                }
            }));
            ui.separator();
            ui.horizontal(|ui| {
                if adding {
                    add = ui.button(format!("{}  Add", icon::PLUS)).clicked();
                    cancel = ui.button("Cancel").clicked();
                }
                if ui.button(format!("{}  Reset to defaults", icon::ARROW_COUNTER_CLOCKWISE)).clicked() {
                    *study = Study { height: study.height, off: study.off, ..Study::standard(&study.id) };
                }
            });
        });
        if add {
            study.off = false;
            self.adding = None;
            self.views[self.active].dirty = true;
        }
        if *study != before {
            self.views[self.active].dirty = true;
        }
        if !open || own_levels || add || cancel {
            self.editing = None;
        }
        if own_levels {
            self.show_levels();
        }
    }

    fn alert_window(&mut self, ctx: &egui::Context) {
        let Some(t) = dialog_open(ctx, "alert", self.alert_open) else { return };
        let symbol = self.state.layout.panes[self.active].symbol.clone();
        let last = self.quotes.get(&symbol).map(|q| q.0).or_else(|| self.bars.get(&self.key(self.active)).and_then(|b| b.last()).map(|b| b.c));
        let mut open = true;
        let mut done = false;
        let bad = theme::blend(self.styled.0).with(&self.state.look).down;
        dialog(ctx, "New alert", "alert", t, &mut open, |ui| {
            kit::width(ui, 360.0);
            let value = openview::core::parse_price(&self.alert_price).filter(|v| *v > 0.0);
            kit::card(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(6.0);
                    self.marks.inline(ui, &symbol, "");
                    let now = last.map(|l| format!("{}, now {}", symbol.name, price(l))).unwrap_or_else(|| symbol.name.clone());
                    ui.label(RichText::new(now).size(12.0).color(ui.visuals().weak_text_color()));
                    ui.label(RichText::new("Tell me when price reaches").font(bold(14.0)));
                    ui.add(egui::TextEdit::singleline(&mut self.alert_price).font(mono(28.0)).align(egui::Align2::CENTER_CENTER).desired_width(220.0));
                    if let (Some(v), Some(l)) = (value, last) {
                        ui.label(RichText::new(format!("{}{} from now", if v >= l { "+" } else { "-" }, price((v - l).abs()))).size(12.0));
                    }
                    if value.is_none() && !self.alert_price.trim().is_empty() {
                        ui.label(RichText::new(openview::core::PRICE_HELP).size(12.0).color(bad));
                    }
                    ui.add_space(6.0);
                });
            });
            ui.add_space(8.0);
            if kit::primary_enter(ui, value.is_some() && last.is_some(), &format!("{}  Set alert", icon::BELL_RINGING)) {
                if let (Some(v), Some(l)) = (value, last) {
                    self.state.alerts.push(Alert::new(symbol.clone(), v, l));
                    done = true;
                }
            }
        });
        self.alert_open &= open && !done;
    }

    fn fib_window(&mut self, ctx: &egui::Context) {
        let Some(t) = dialog_open(ctx, "fib", self.fib_open) else { return };
        let mut open = true;
        let smc = &mut self.state.smc;
        dialog(ctx, "Fibonacci drawings", "fib", t, &mut open, |ui| {
            let columns = if kit::beside(ui.ctx(), "fib") { 2 } else { 1 };
            kit::width(ui, if columns == 2 { 1000.0 } else { 520.0 });
            kit::wall(ui, columns, [true, false], |ui, layout| {
                if layout {
                    fib_controls(ui, &mut smc.fib_drawn);
                    return;
                }
                kit::heading(ui, "Fibonacci levels");
                if kit::phone(ui.ctx()) {
                    // Two lines a level: a phone has no room for five columns.
                    for l in smc.fib_levels.iter_mut() {
                        ui.horizontal_wrapped(|ui| {
                            ui.add(egui::DragValue::new(&mut l.ratio).range(-10.0..=20.0).speed(0.005).max_decimals(3));
                            ui.color_edit_button_srgb(&mut l.color);
                            motion::check(ui, &mut l.on, "Retracement");
                            motion::check(ui, &mut l.ext, "Extension");
                        });
                        ui.horizontal(|ui| line_controls(ui, &mut l.width, &mut l.dash));
                        ui.add_space(8.0);
                    }
                } else {
                    egui::ScrollArea::horizontal().id_salt("fib").show(ui, |ui| {
                    egui::Grid::new("fib-levels").num_columns(5).spacing([12.0, 4.0]).show(ui, |ui| {
                        for head in ["Level", "Colour", "Retracement", "Extension", "Line"] {
                            ui.label(head);
                        }
                        ui.end_row();
                        for l in smc.fib_levels.iter_mut() {
                            ui.add(egui::DragValue::new(&mut l.ratio).range(-10.0..=20.0).speed(0.005).max_decimals(3));
                            ui.color_edit_button_srgb(&mut l.color);
                            motion::check(ui, &mut l.on, "");
                            motion::check(ui, &mut l.ext, "");
                            ui.horizontal(|ui| line_controls(ui, &mut l.width, &mut l.dash));
                            ui.end_row();
                        }
                    });
                    });
                }
                if ui.button(format!("{}  Reset Fibonacci", icon::ARROW_COUNTER_CLOCKWISE)).clicked() {
                    let fresh = openview::smc::Smc::default();
                    (smc.fib_levels, smc.fib_drawn) = (fresh.fib_levels, fresh.fib_drawn);
                }
            });
        });
        self.fib_open &= open;
    }

    fn colours_window(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(t) = dialog_open(ctx, "colours", self.colours_open) else { return };
        let mut open = true;
        let light = self.styled.0;
        let state = &mut self.state;
        let name = &mut self.look_name;
        dialog(ctx, "Colours", "colours", t, &mut open, |ui| {
            kit::width(ui, if kit::beside(ui.ctx(), "colours") { 520.0 } else { 340.0 });
            ui.horizontal_wrapped(|ui| {
                for (label, look) in openview::look::builtin() {
                    if ui.button(label).on_hover_text("Use this ready-made look").clicked() {
                        state.look = look;
                        state.chart.forget_all();
                    }
                }
            });
            if !state.looks.is_empty() {
                let mut gone = None;
                for (label, look) in &state.looks {
                    ui.horizontal(|ui| {
                        if ui.button(label).on_hover_text("Use your saved look").clicked() {
                            state.look = look.clone();
                            state.chart.forget_all();
                        }
                        if named(ui.add(egui::Button::new(icon::TRASH).min_size(vec2(24.0, 24.0))).on_hover_text("Delete this look"), &format!("Delete the look {label}")).clicked() {
                            gone = Some(label.clone());
                        }
                    });
                }
                if let Some(g) = gone {
                    state.looks.remove(&g);
                }
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(name).hint_text("Name this look").desired_width(170.0));
                if ui.button(format!("{}  Save", icon::FLOPPY_DISK)).on_hover_text("Keep these colours under that name").clicked() && !name.trim().is_empty() {
                    state.looks.insert(name.trim().to_string(), state.look.clone());
                    name.clear();
                }
            });
            ui.separator();
            // Beside the chart they stand in two columns, all in view.
            let slots = openview::look::SLOTS;
            let columns = if kit::beside(ui.ctx(), "colours") { 2 } else { 1 };
            kit::wall(ui, columns, slots.chunks(slots.len().div_ceil(columns)).enumerate(), |ui, (k, part)| {
            egui::Grid::new(("slots", k)).num_columns(3).spacing([12.0, 6.0]).show(ui, |ui| {
                for &(id, label) in part {
                    ui.label(label);
                    // Every slot but the accent belongs to the chart.
                    let now = if id == "accent" { pal } else { crate::canvas::paint(state, light).pal }.slot(id);
                    let mut c = [now.r(), now.g(), now.b()];
                    if named(ui.color_edit_button_srgb(&mut c), label).changed() {
                        state.look.insert(id.to_string(), c);
                        state.chart.forget(id);
                    }
                    if state.look.contains_key(id) && named(ui.add(egui::Button::new(icon::ARROW_COUNTER_CLOCKWISE).min_size(vec2(24.0, 24.0))).on_hover_text("Back to the theme colour"), &format!("{label}: back to the theme colour")).clicked() {
                        state.look.remove(id);
                        state.chart.forget(id);
                    }
                    ui.end_row();
                }
            });
            });
            ui.label(RichText::new("Zone and structure colours are in each indicator's settings.").size(12.0));
        });
        self.colours_open &= open;
    }

    fn levels_window(&mut self, ctx: &egui::Context) {
        let Some(t) = dialog_open(ctx, "levels", self.levels_open) else { return };
        let symbol = self.state.layout.panes[self.active].symbol.clone();
        let auto = self.views[self.active].levels;
        let mut open = true;
        let mut changed = false;
        let bad = theme::blend(self.styled.0).with(&self.state.look).down;
        dialog(ctx, &format!("Levels on {}", symbol.name), "levels", t, &mut open, |ui| {
            ui.horizontal(|ui| {
                self.marks.inline(ui, &symbol, "");
                ui.label(RichText::new(&symbol.name).font(bold(14.0)));
            });
            kit::width(ui, 420.0);
            kit::card(ui, |ui| {
                for ((name, text), auto) in LEVEL_NAMES.iter().zip(&mut self.level_text).zip(auto) {
                    let glyph = if name.starts_with('R') { icon::ARROW_LINE_UP } else if name.starts_with('S') { icon::ARROW_LINE_DOWN } else { icon::DOT_OUTLINE };
                    kit::row(ui, glyph, name, "", |ui| {
                        let hint = auto.map(|v| format!("auto {}", price(v))).unwrap_or_else(|| "auto".into());
                        changed |= ui.add(egui::TextEdit::singleline(text).hint_text(hint).font(mono(13.0)).desired_width(130.0)).changed();
                    });
                }
            });
            if self.level_text.iter().any(|t| !t.trim().is_empty() && openview::core::parse_price(t).is_none()) {
                ui.label(RichText::new(openview::core::PRICE_HELP).size(12.0).color(bad));
            }
            ui.add_space(8.0);
            if kit::secondary(ui, true, &format!("{}  All automatic", icon::MAGIC_WAND)) {
                self.level_text = Default::default();
                changed = true;
            }
            ui.label(RichText::new("Empty boxes follow yesterday's pivot points.").size(12.0));
            kit::group(ui, "Pivots", |ui| {
                kit::toggle(ui, icon::TABLE, "Table on the chart", "Yesterday and every level", &mut self.state.pivot_table);
                kit::row(ui, icon::CLOCK, "Crypto day starts", "MetaTrader uses UTC+2 or 3", |ui| {
                    kit::seg(ui, &mut self.state.pivot_day, &[(0, "UTC"), (2, "+2"), (3, "+3")]);
                });
            });
        });
        if changed {
            let set = self.level_text.clone().map(|t| openview::core::parse_price(&t).filter(|v| *v > 0.0).unwrap_or(0.0));
            if set == [0.0; 6] {
                self.state.levels.remove(&drawing_key(&symbol));
            } else {
                self.state.levels.insert(drawing_key(&symbol), set);
            }
        }
        self.levels_open &= open;
    }

    /// TradingView's keys.
    fn keys(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        // The first-run card has the keyboard to itself.
        if ctx.egui_wants_keyboard_input() || (!self.state.onboarded && !self.guard.on()) {
            return;
        }
        let i = self.active;
        let hit = |m: Modifiers, k: Key| {
            let hit = ctx.input_mut(|x| x.consume_key(m, k));
            if hit {
                motion::jump(ctx);
            }
            hit
        };
        if !egui::Popup::is_any_open(ctx) && hit(Modifiers::NONE, Key::Escape) {
            self.tool = None;
            self.pending.clear();
            self.selected = None;
            self.typed_tf.clear();
        }
        if hit(Modifiers::NONE, Key::Delete) || (self.typed_tf.is_empty() && hit(Modifiers::NONE, Key::Backspace)) {
            self.delete_selected();
        }
        for (k, tool) in [(Key::T, Tool::Trend), (Key::H, Tool::HLine), (Key::V, Tool::VLine), (Key::C, Tool::Cross), (Key::F, Tool::FibRetracement)] {
            if hit(Modifiers::ALT, k) {
                self.tool = Some(tool);
                self.pending.clear();
            }
        }
        if hit(Modifiers::ALT | Modifiers::SHIFT, Key::R) {
            self.tool = Some(Tool::Rect);
            self.pending.clear();
        }
        if hit(Modifiers::ALT, Key::R) {
            self.views[i].home();
        }
        let p = &mut self.state.layout.panes[i];
        if hit(Modifiers::ALT, Key::L) {
            p.log = !p.log;
        }
        if hit(Modifiers::ALT, Key::P) {
            p.percent = !p.percent;
        }
        if hit(Modifiers::COMMAND, Key::Z) {
            if let Some(back) = self.past.pop() {
                self.state.drawings = back.clone();
                self.present = back;
                // Ctrl+Z has stepped back already; Undo must not add them again.
                self.wiped = None;
                self.selected = None;
            }
        }
        if hit(Modifiers::COMMAND, Key::K) {
            self.picking = Some(Picking::Main);
            self.query.clear();
        }
        let v = &mut self.views[i];
        if hit(Modifiers::COMMAND, Key::ArrowUp) {
            v.zoom(1.25, 0.0);
        }
        if hit(Modifiers::COMMAND, Key::ArrowDown) {
            v.zoom(0.8, 0.0);
        }
        for (k, step) in [(Key::ArrowLeft, 1.0), (Key::ArrowRight, -1.0)] {
            if hit(Modifiers::COMMAND, k) {
                v.offset += step * 20.0;
            }
            if hit(Modifiers::NONE, k) {
                v.offset += step;
            }
        }
        // Digits then Enter pick a timeframe; a letter opens symbol search.
        if self.open_dialogs() != 0 {
            return;
        }
        let text: String = ctx.input(|x| {
            x.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.clone()) } else { None }).collect()
        });
        if ctx.input(|x| x.modifiers.alt || x.modifiers.command) {
            return;
        }
        for c in text.chars() {
            if c.is_ascii_digit() || (!self.typed_tf.is_empty() && "mhHdDwWMsStT".contains(c)) {
                self.typed_tf.push(c);
            } else if self.typed_tf.is_empty() && c.is_ascii_alphabetic() {
                self.picking = Some(Picking::Main);
                self.query = c.to_ascii_uppercase().to_string();
                motion::jump(ctx);
                break;
            }
        }
        if !self.typed_tf.is_empty() {
            if hit(Modifiers::NONE, Key::Backspace) {
                self.typed_tf.pop();
            }
            if hit(Modifiers::NONE, Key::Enter) {
                match openview::core::read_timeframe(&self.typed_tf) {
                    Some(k) => {
                        self.state.layout.panes[i].tf = k;
                        self.views[i].reset();
                    }
                    None => self.toast = Some((format!("No timeframe \"{}\"", self.typed_tf), Instant::now())),
                }
                self.typed_tf.clear();
            }
        }
    }

    /// Remember drawings as they were before each finished change.
    fn remember(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.any_down()) || self.state.drawings == self.present {
            return;
        }
        self.past.push(std::mem::replace(&mut self.present, self.state.drawings.clone()));
        if self.past.len() > 100 {
            self.past.remove(0);
        }
    }

    fn charts(&mut self, ui: &mut egui::Ui, pal: Palette, cells: &[(usize, Rect)]) {
        let count = self.state.layout.count;
        // The drawing bars and the label box sit over the chart in use.
        let full = cells.iter().find(|c| c.0 == self.active).or(cells.first()).map_or_else(|| ui.available_rect_before_wrap(), |c| c.1);
        for &(i, rect) in cells {
            let key = self.key(i);
            let dkey = drawing_key(&key.0);
            let past = !self.state.chart.alerts.only_active;
            let alerts = self.state.alerts.iter().filter(|a| (past || !a.fired || motion::pulse(ui.ctx(), a.price).is_some()) && a.symbol == key.0).map(|a| (a.price, a.above, a.fired)).collect();
            let info = self.chart_info(&key);
            let paint = crate::canvas::paint(&self.state, self.styled.0);
            let day = self.pivot_bar(i, &key);
            self.views[i].day = day;
            self.views[i].levels = day.map_or([None; 7], |d| openview::overlays::floor_levels(d).map(Some));
            let mut pane = self.state.layout.panes[i].clone();
            let mt5_ready = self.mt5_ready();
            let empty = self.why_empty(key.0.src);
            let drawings = self.state.drawings.entry(dkey.clone()).or_default();
            let active = i == self.active;
            let mut none_selected = None;
            let mut none_pending = Vec::new();
            let locks: Vec<(usize, &[Bar])> = Self::locks_of(&pane).into_iter().filter_map(|tf| self.bars.get(&(key.0.clone(), tf)).map(|b| (tf, b.as_slice()))).collect();
            let cx = Ctx {
                locks,
                pal: paint.pal,
                set: &self.state.chart,
                paint,
                info,
                hide_tags: self.state.hide_tags,
                unadded: self.adding.filter(|a| a.0 == i).map(|a| a.1),
                bars: self.bars.get(&key).map(Vec::as_slice).unwrap_or(&[]),
                drawings,
                selected: if active { &mut self.selected } else { &mut none_selected },
                pending: if active { &mut self.pending } else { &mut none_pending },
                tool: if active { self.tool } else { None },
                magnet: self.magnet,
                alerts,
                active: active && count > 1,
                index: i,
                smc: &self.state.smc,
                custom: &self.state.custom,
                levels: self.state.levels.get(&dkey).copied().unwrap_or_default(),
                past_levels: self.state.past_levels,
                long_levels: self.state.long_levels,
                table: self.state.pivot_table,
                bid_ask: self.books.get(&key.0).copied(),
                change: self.quotes.get(&key.0).map(|q| q.1),
                nodata: empty.or_else(|| self.nodata.get(&key).map(String::as_str)),
                loading: self.loading.get(&key).copied(),
                trade: (key.0.src == Source::Mt5 && mt5_ready && empty.is_none()).then(|| chart::Trade {
                    positions: self.trade.positions.iter().filter(|p| p.symbol == key.0.name).cloned().collect(),
                    resting: self.trade.resting.iter().filter(|o| o.symbol == key.0.name).cloned().collect(),
                    volume: self.trade.volume_for(&key.0.name),
                    per_unit: self.trade.values.get(&key.0.name).copied().unwrap_or(0.0),
                    currency: self.trade.account.as_ref().map_or_else(String::new, |a| a.currency.clone()),
                    draft: if self.trade.draft.0 == key.0.name { self.trade.draft.1.clone() } else { Vec::new() },
                    // A phone only looks at the PC's trades.
                    read_only: cfg!(target_os = "android"),
                    busy: self.trade.waiting_stops(),
                }),
            };
            // Anything that changes what the cell shows (not the live data) crossfades.
            let print = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                // Dragging a pane's edge is not a change to fade between.
                let studies = format!("{:?}", pane.studies.iter().map(|s| Study { height: None, ..s.clone() }).collect::<Vec<_>>());
                (&pane.symbol, pane.tf, pane.kind.name(), studies, pane.log, pane.percent).hash(&mut h);
                (cx.drawings.len(), self.views[i].replay.is_some(), cx.levels.map(f64::to_bits)).hash(&mut h);
                format!("{:?}", self.state.look).hash(&mut h);
                format!("{:?}{:?}", cx.smc, cx.custom).hash(&mut h);
                h.finish()
            };
            let layer = ui.layer_id();
            let painted = |ui: &egui::Ui| ui.ctx().graphics(|g| g.get(layer).map_or(0, |l| l.all_entries().len()));
            let start = painted(ui);
            // A chart draws nothing outside its own card.
            let mut cell = ui.new_child(egui::UiBuilder::new().id_salt(("cell", i)).max_rect(rect));
            cell.set_clip_rect(rect.intersect(ui.clip_rect()));
            let actions = chart::show(&mut cell, rect, &mut pane, &mut self.views[i], cx);
            let path = self.path_of(&pane.symbol).to_string();
            if let Some(at) = self.views[i].logo {
                self.marks.paint(&ui.painter_at(rect), at, &pane.symbol, &path);
            }
            let shapes = || ui.ctx().graphics(|g| g.get(layer).map(|l| l.all_entries().skip(start).cloned().collect()).unwrap_or_default());
            self.stage.cell(ui.ctx(), i, print, shapes);
            if self.state.drawings.get(&dkey).is_some_and(Vec::is_empty) {
                self.state.drawings.remove(&dkey);
            }
            for a in actions {
                match a {
                    Action::Focus => {
                        if self.active != i {
                            self.active = i;
                            self.selected = None;
                            self.pending.clear();
                        }
                    }
                    Action::RemoveStudy(k) => {
                        pane.studies.remove(k.min(pane.studies.len() - 1));
                        self.views[i].dirty = true;
                        self.editing = None;
                    }
                    Action::EditStudy(k) => {
                        self.active = i;
                        self.editing = Some(k);
                    }
                    Action::ToolDone => self.tool = None,
                    Action::ToggleStudy(k) => {
                        if let Some(s) = pane.studies.get_mut(k) {
                            s.off = !s.off;
                            self.views[i].dirty = true;
                        }
                    }
                    Action::AddAlert(level) => {
                        let last = self.quotes.get(&pane.symbol).map(|q| q.0).or_else(|| self.bars.get(&key).and_then(|b| b.last()).map(|b| b.c));
                        if let Some(last) = last {
                            self.state.alerts.push(Alert::new(pane.symbol.clone(), level, last));
                            self.toast = Some((format!("Alert on {} at {}", pane.symbol.name, price(level)), Instant::now()));
                        }
                    }
                    Action::OpenNews => self.news_open = true,
                    Action::DrawLevel(p) => {
                        let t = self.bars.get(&key).and_then(|b| b.last()).map_or(0, |b| b.t);
                        self.state.drawings.entry(dkey.clone()).or_default().push(openview::draw::Drawing { tool: Tool::HLine, at: vec![Anchor { t, p }], text: String::new(), look: Default::default() });
                    }
                    Action::OpenSettings => self.settings = Some(settings::HOME),
                    Action::Trade(ask) => {
                        let _ = self.request(ask);
                    }
                }
            }
            self.state.layout.panes[i] = pane;
        }
        self.look_back();
        self.stage.keep_cells(count);
        self.stage.paint_cells(ui.painter());
        self.drawing_bars(ui.ctx(), pal, full);
        // Text of the selected label drawing. It takes the keyboard as the label is
        // picked, so typing goes there and not to the symbol search.
        let key = drawing_key(&self.state.layout.panes[self.active].symbol);
        let label = self.selected.filter(|_| !self.drawing_open).and_then(|i| Some((i, self.state.drawings.get_mut(&key)?.get_mut(i)?))).filter(|(_, d)| d.tool == Tool::Text);
        let Some((i, d)) = label else {
            self.label_focused = None;
            return;
        };
        let first = self.label_focused != Some(i);
        self.label_focused = Some(i);
        egui::Area::new(egui::Id::unique("label-text")).order(egui::Order::Foreground).fixed_pos(full.center_bottom() - vec2(120.0, 60.0)).show(ui.ctx(), |ui| {
            theme::solid(ui.style()).show(ui, |ui| {
                let mut out = egui::TextEdit::singleline(&mut d.text).desired_width(220.0).hint_text("Label text").show(ui);
                if first {
                    out.response.request_focus();
                    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(d.text.chars().count()));
                    out.state.cursor.set_char_range(Some(all));
                    out.state.store(ui.ctx(), out.response.id);
                }
            });
        });
    }

    fn cue(&self, cue: Cue) {
        let set = &self.state.chart.trading;
        cue::play(cue, set.tone, if self.state.sound && set.sound { set.volume } else { 0.0 }, self.state.vibrate);
    }

    fn open_dialogs(&self) -> u32 {
        [
            self.picking.is_some(),
            self.indicators_open,
            self.editing.is_some(),
            self.alert_open,
            self.settings.is_some(),
            self.levels_open,
            self.fib_open,
            self.colours_open,
            self.agent_open,
            self.account_open,
            self.trade.has_ticket(),
            self.trade.has_bulk(),
            self.trade.guards,
            self.trade.has_split(),
            self.trade.ask_one_click,
            self.news_open,
            self.drawing_open,
            self.pine.is_some(),
            self.trade.has_edit(),
            self.trade.sheet,
            self.switching.open,
            self.replay.open,
            self.menu_sheet,
            self.tf_sheet,
        ]
        .iter()
        .enumerate()
        .fold(0, |mask, (i, &on)| mask | (u32::from(on) << i))
    }

    fn close_dialogs(&mut self, mask: u32) {
        let on = |i: u32| mask & (1 << i) != 0;
        self.replay.open &= !on(21);
        self.menu_sheet &= !on(22);
        self.tf_sheet &= !on(23);
        if on(0) {
            self.picking = None;
        }
        self.indicators_open &= !on(1);
        if on(2) {
            self.editing = None;
        }
        self.alert_open &= !on(3);
        if on(4) {
            self.settings = None;
        }
        self.levels_open &= !on(5);
        self.fib_open &= !on(6);
        self.colours_open &= !on(7);
        self.agent_open &= !on(8);
        self.account_open &= !on(9);
        self.switching.open &= !on(20);
        if on(18) {
            self.drop_edit();
        }
        self.trade.close(on(10), on(11), on(12), on(13), false);
        self.trade.sheet &= !on(19);
        self.trade.ask_one_click &= !on(14);
        self.news_open &= !on(15);
        self.drawing_open &= !on(16);
        // Typed code goes only by the close button.
        if on(17) && self.pine.as_ref().is_some_and(|p| p.code.trim().is_empty()) {
            self.pine = None;
        }
    }

    /// Only one dialog is up: a new one closes the rest, and so does a click on
    /// the chart or a panel.
    fn one_dialog(&mut self, ctx: &egui::Context) {
        let now = self.open_dialogs();
        let new = now & !self.shown;
        let toast_up = ctx.data(|d| d.get_temp::<u64>(egui::Id::unique("toast-up"))) == Some(ctx.cumulative_pass_nr());
        let fading = ctx.data(|d| d.get_temp::<u64>(egui::Id::unique("dialog-fading"))) == Some(ctx.cumulative_pass_nr());
        let more = blur::menus(ctx, self.state.blur && now == 0, self.updates.is_open() || toast_up || self.setup_up(), &self.stage.glass(ctx)) || fading;
        // The press that opens a box or a menu is the last moment without it on screen.
        let (pressed, held) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.any_down() || i.pointer.any_released()));
        if self.state.blur && pressed && now == 0 && !self.setup_up() && !egui::Popup::is_any_open(ctx) {
            blur::request(ctx);
        } else if self.shown == 0 && now != 0 {
            if !blur::ready(ctx) {
                blur::request(ctx);
            }
        } else if now == 0 && !more && !held {
            blur::forget(ctx);
        }
        if new != 0 {
            // A menu left open behind a new box would take the first Escape for itself.
            egui::Popup::close_all(ctx);
            // Keep the newest; the rest go.
            self.close_dialogs(now & !(1 << (31 - new.leading_zeros())));
        } else if now != 0 && now == self.shown {
            let outside = ctx.input(|i| i.pointer.primary_clicked().then(|| i.pointer.interact_pos()).flatten());
            let below = outside.and_then(|p| ctx.layer_id_at(p)).is_some_and(|l| l.order == egui::Order::Background);
            if below {
                self.close_dialogs(now);
            }
        }
        self.shown = self.open_dialogs();
    }

    fn replay_bar(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let small = phone::compact(ui.ctx());
        let len = self.bars.get(&self.key(self.active)).map_or(0, Vec::len);
        let v = &mut self.views[self.active];
        ui.horizontal(|ui| {
            // A phone keeps icons only, and one menu for the speed, so all fit.
            ui.spacing_mut().button_padding = if small { vec2(if kit::finger() { 14.0 } else { 11.0 }, 10.0) } else { vec2(if kit::finger() { 14.0 } else { 10.0 }, 6.0) };
            if small {
                ui.spacing_mut().interact_size.y = 44.0;
            }
            let word = |glyph: &str, text: &str| if small { glyph.to_string() } else { format!("{glyph}  {text}") };
            // The close button takes its place first, so nothing pushes it off.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if named(ui.button(icon::X).on_hover_text("Back to live prices"), "Back to live prices").clicked() {
                    v.replay = None;
                    v.pick = false;
                    v.playing = false;
                    v.dirty = true;
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if named(ui.selectable_label(v.pick, word(icon::SCISSORS, "Select bar")), "Select bar").clicked() {
                        v.pick = !v.pick;
                        v.playing = false;
                    }
                    if !small {
                        ui.separator();
                    }
                    // Before a bar is picked these do nothing; a phone shows the hint in their place.
                    if !small || v.replay.is_some() {
                        ui.add_enabled_ui(v.replay.is_some(), |ui| {
                            let (glyph, text) = if v.playing { (icon::PAUSE, "Pause") } else { (icon::PLAY, "Play") };
                            if named(ui.button(word(glyph, text)), text).clicked() {
                                v.playing = !v.playing;
                                if v.playing {
                                    v.replay = v.replay.map(|n| crate::chart::play_from(n, len));
                                    v.dirty = true;
                                }
                            }
                            if named(ui.button(icon::SKIP_BACK).on_hover_text("Back one bar"), "Back one bar").clicked() {
                                v.replay = v.replay.map(|n| n.saturating_sub(1).max(2));
                                v.dirty = true;
                            }
                            if named(ui.button(icon::SKIP_FORWARD).on_hover_text("Forward one bar"), "Forward one bar").clicked() {
                                v.replay = v.replay.map(|n| (n + 1).min(len));
                                v.dirty = true;
                            }
                            let speeds = [(0.5, "0.5x"), (1.0, "1x"), (3.0, "3x"), (10.0, "10x")];
                            if small {
                                let face = format!("{}x {}", self.speed, icon::CARET_UP);
                                let res = ui.menu_button(face, |ui| {
                                    for (speed, name) in speeds {
                                        ui.selectable_value(&mut self.speed, speed, name);
                                    }
                                });
                                named(res.response, "Replay speed");
                            } else {
                                for (speed, name) in speeds {
                                    ui.selectable_value(&mut self.speed, speed, name);
                                }
                            }
                        });
                    }
                    if v.replay.is_none() {
                        let hint = if small { "Tap a bar to start." } else { "Click a bar on the chart to start there." };
                        ui.add(egui::Label::new(RichText::new(hint).color(pal.mute)).truncate());
                    }
                });
            });
        });
    }

    fn replay_step(&mut self, ctx: &egui::Context) {
        if !self.views.iter().any(|v| v.playing) {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        if self.replayed.elapsed() < Duration::from_secs_f32(0.4 / self.speed) {
            return;
        }
        self.replayed = Instant::now();
        for i in 0..self.state.layout.count {
            let len = self.bars.get(&self.key(i)).map(|b| b.len()).unwrap_or(0);
            let v = &mut self.views[i];
            if v.playing {
                v.replay = v.replay.map(|n| (n + 1).min(len));
                v.playing = v.replay.is_some_and(|n| n < len);
                v.dirty = true;
            }
        }
    }

    fn autosave(&mut self, force: bool) {
        if !force && self.saved_at.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.saved_at = Instant::now();
        let now = serde_json::to_string(&self.state).unwrap_or_default();
        if now != self.saved {
            match self.state.save(&self.path) {
                Ok(()) => self.saved = now,
                Err(e) => self.toast = Some((openview::errors::SAVE.report(&e.to_string()), Instant::now())),
            }
        }
    }
}

/// Screen pixels covered by the system (left, top, right, bottom).
fn covered() -> [i32; 4] {
    #[cfg(target_os = "android")]
    return crate::android::insets();
    // For trying a phone's cutout and buttons on a computer, as "left,top,right,bottom".
    #[cfg(not(target_os = "android"))]
    {
        let mut out = [0; 4];
        if let Ok(text) = std::env::var("OPENVIEW_INSETS") {
            out.iter_mut().zip(text.split(',')).for_each(|(o, v)| *o = v.trim().parse().unwrap_or(0));
        }
        out
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        #[cfg(target_os = "android")]
        self.typing.input(raw);
        self.guard.swallow(raw);
        if !cfg!(target_os = "android") && std::env::var_os("OPENVIEW_INSETS").is_none() {
            return;
        }
        // Asked twice a second, and again at once when the screen changes shape.
        if self.insets.0.elapsed() > Duration::from_millis(500) || self.insets.1 != raw.screen_rect {
            self.insets = (Instant::now(), raw.screen_rect, covered());
        }
        let [l, t, r, b] = self.insets.2.map(|v| v as f32 / ctx.pixels_per_point());
        raw.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 { left: l, right: r, top: t, bottom: b }));
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        // What shows behind the system's bars.
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.switches();
        self.pump(ctx);
        self.guard();
        self.wishes();
        self.feeds.hands(self.trade.hands(ctx.input(|i| i.pointer.has_pointer()), self.state.agent_control));
        self.serve_agent(ctx);
        self.sync(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.second_currency(&ctx);
        let held = self.hold_pointer(&ctx);
        // Everything is laid out inside what the camera, status bar and buttons leave free.
        let free = ctx.content_rect();
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(free));
        inside.set_clip_rect(free);
        let ui = &mut inside;
        openview::cloud::drawn();
        // A new theme waits for a picture of the old one, which then clears away over it.
        let wanted = self.state.dark;
        let drawn_dark = motion::fade_theme(&ctx, wanted);
        self.state.dark = drawn_dark;
        theme::FAMILY.store(self.state.theme, std::sync::atomic::Ordering::Relaxed);
        crate::canvas::begin(&self.state);
        let t = &self.state.chart.trading;
        theme::set_sides(t.sell, t.buy);
        // Filled again below, while the ticket is open.
        self.trade.draft.1.clear();
        self.news_tick(&ctx);
        if cfg!(target_os = "android") && ctx.input(|i| i.pointer.any_click()) {
            self.cue(Cue::Tap);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            motion::jump(&ctx);
        }
        // An open menu or colour choice takes Escape for itself.
        if self.shown != 0 && !egui::Popup::is_any_open(&ctx) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.close_dialogs(u32::MAX);
        }
        self.keys(&ctx);
        self.replay_step(&ctx);
        let light = if self.state.dark { 0.0 } else { 1.0 };
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("blur-on"), self.state.blur));
        let zoom = [1.0, 0.9, 1.12][usize::from(self.state.size.min(2))];
        if ctx.zoom_factor() != zoom {
            ctx.set_zoom_factor(zoom);
        }
        let look = format!("{:?}{}{}{}{}", self.state.look, self.state.theme, self.state.compact, self.state.corners, motion::reduced());
        if (light, &look) != (self.styled.0, &self.styled.1) {
            theme::apply(&ctx, light, !motion::reduced(), &self.state.look, self.state.compact, self.state.corners);
            // This frame's page was made with the old style.
            ui.set_style(ctx.global_style());
            self.styled = (light, look);
        }
        let pal = theme::blend(light).with(&self.state.look);
        let frame = |margin: i8| egui::Frame::new().fill(pal.panel).inner_margin(margin);
        if phone::compact(&ctx) {
            egui::Panel::top("phone-top").show_separator_line(false).frame(frame(6)).show(ui, |ui| self.phone_bar(ui, pal));
            // A phone on its side has no height for a second bar: the top one carries it.
            if !kit::short(&ctx) {
                egui::Panel::bottom("status").show_separator_line(false).frame(frame(3)).show(ui, |ui| self.bottom_bar(ui, pal));
            }
        } else {
            egui::Panel::top("top").show_separator_line(false).frame(frame(6)).show(ui, |ui| self.top_bar(ui, pal));
            egui::Panel::bottom("status").show_separator_line(false).frame(frame(3)).show(ui, |ui| self.bottom_bar(ui, pal));
        }
        let mut replaying = self.views[self.active].replay.is_some() || self.views[self.active].pick;
        egui::Panel::bottom("replay").resizable(false).show_separator_line(false).frame(frame(5)).show_collapsible(ui, &mut replaying, |ui| self.replay_bar(ui, pal));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(pal.panel)).show(ui, |ui| {
            if !phone::compact(&ctx) {
                self.cards(ui, pal);
                return;
            }
            let all = ui.available_rect_before_wrap();
            let one = self.active.min(self.state.layout.count - 1);
            self.charts(ui, pal, &[(one, all)]);
        });
        self.drawing_window(&ctx, pal);
        self.app_settings_window(&ctx, pal);
        self.symbol_window(&ctx, pal);
        self.indicator_window(&ctx, pal);
        self.settings_window(&ctx);
        self.alert_window(&ctx);
        self.levels_window(&ctx);
        self.update_window(&ctx);
        self.fib_window(&ctx);
        self.news_window(&ctx, pal);
        self.colours_window(&ctx, pal);
        self.agent_window(&ctx);
        self.pine_window(&ctx);
        self.account_window(&ctx);
        self.ticket_window(&ctx, pal);
        self.setup_window(&ctx, pal);
        self.replay_window(&ctx, pal);
        self.one_click_window(&ctx, pal);
        self.accounts_window(&ctx, pal);
        self.stops_window(&ctx, pal);
        self.order_sheet(&ctx, pal);
        self.bulk_window(&ctx, pal);
        self.guard_window(&ctx, pal);
        self.split_window(&ctx, pal);
        self.phone_sheets(&ctx);
        self.toasts(&ctx, pal);
        if !self.typed_tf.is_empty() {
            self.typed_shown.clone_from(&self.typed_tf);
        }
        let t = motion::presence(&ctx, egui::Id::unique("typed-tf-t"), !self.typed_tf.is_empty());
        if t > 0.0 {
            let shown = egui::Area::new(egui::Id::unique("typed-tf")).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).fade_in(false).interactable(false).show(&ctx, |ui| {
                ui.set_opacity(t);
                theme::solid(ui.style()).show(ui, |ui| ui.label(RichText::new(format!("{}  {}", icon::TIMER, self.typed_shown)).font(bold(20.0))));
            });
            motion::swell(&shown.response, t);
        }
        self.one_dialog(&ctx);
        #[cfg(target_os = "android")]
        self.typing.frame(&ctx, crate::android::prompt);
        // Unless it was switched in this frame, the choice comes back before it is saved.
        if self.state.dark == drawn_dark {
            self.state.dark = wanted;
        }
        self.remember(&ctx);
        self.autosave(ctx.input(|i| i.viewport().close_requested()));
        self.trade.save();
        crate::cursor::finish(&ctx);
        self.lock_layer(&ctx, pal, held);
        self.stage.finish(&ctx);
        motion::fade_paint(&ctx);
        // The clock and data ages keep moving without input.
        ctx.request_repaint_after(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::{fitting, put_back, short};
    use openview::core::read_timeframe as timeframe;

    #[test]
    fn extras_that_do_not_fit_leave_room_for_more() {
        let widths = [42.0; 8];
        assert_eq!(fitting(1000.0, &widths), 8);
        assert_eq!(fitting(378.0, &widths), 8);
        assert_eq!(fitting(377.0, &widths), 6);
        assert_eq!(fitting(210.0, &widths), 3);
        assert_eq!(fitting(0.0, &widths), 0);
    }

    #[test]
    fn every_indicator_says_how_to_read_it() {
        let silent: Vec<&str> = openview::indicators::ALL.iter().map(|i| i.id).filter(|id| super::about_indicator(id).is_none()).collect();
        assert!(silent.is_empty(), "{silent:?}");
    }

    #[test]
    fn long_names_are_cut() {
        assert_eq!(short("BTCUSDT"), "BTCUSDT");
        assert_eq!(short("ABCDEFGHIJKLMN"), "ABCDEFGHIJKLMN");
        assert_eq!(short("ABCDEFGHIJKLMNOP"), "ABCDEFGHIJKLM\u{2026}");
    }

    #[test]
    fn undo_puts_drawings_back_first() {
        let mut all = std::collections::BTreeMap::from([("a".to_string(), vec![3])]);
        put_back(&mut all, "a".to_string(), vec![1, 2]);
        put_back(&mut all, "b".to_string(), vec![4]);
        assert_eq!(all["a"], [1, 2, 3]);
        assert_eq!(all["b"], [4]);
    }

    #[test]
    fn typed_timeframes() {
        assert_eq!(timeframe("1"), Some(0));
        assert_eq!(timeframe("15"), Some(3));
        assert_eq!(timeframe("60"), Some(5));
        assert_eq!(timeframe("4h"), Some(7));
        assert_eq!(timeframe("1d"), Some(10));
        assert_eq!(timeframe("1M"), Some(12));
        assert_eq!(timeframe("7").map(openview::core::label).as_deref(), Some("7m"), "any number works");
    }
}
