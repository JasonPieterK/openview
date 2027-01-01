//! Every way an order can leave the app, against the Trading switch and the child lock.

use super::*;
use openview::feed::Feeds;
use openview::mt5::Msg;
use serde_json::json;
use std::sync::mpsc::Receiver;

struct Rig {
    app: App,
    ctx: egui::Context,
    sent: Receiver<Msg>,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn rig(name: &str) -> Rig {
    // The app reads its place from the environment, which all tests share.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("openview-orders-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::env::set_var("OPENVIEW_DEMO", "1");
    std::env::set_var("OPENVIEW_STATE", dir.join("state.json"));
    let ctx = egui::Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    std::env::remove_var("OPENVIEW_STATE");
    std::env::remove_var("OPENVIEW_DEMO");
    let (feeds, sent) = Feeds::probe();
    app.feeds = feeds;
    app.state.onboarded = true;
    // No news is fetched.
    let e = &mut app.state.chart.events;
    (e.economic, e.latest, e.notify) = (false, false, false);
    Rig { app, ctx, sent, dir }
}

impl Rig {
    /// Two open trades and a waiting order, one-click on, an agent allowed to trade.
    fn fresh(&mut self) {
        let t = &mut self.app.trade;
        let p = |ticket, buy, profit| Position { ticket, symbol: "XAUUSD".into(), buy, volume: 0.3, open: 2000.0, now: if buy { 2010.0 } else { 1990.0 }, profit, ..Default::default() };
        t.account = Some(Account { login: 7, trade_allowed: true, demo: true, day: 5, equity: 10_000.0, ..Default::default() });
        t.positions = vec![p(1, true, 20.0), p(2, false, -10.0)];
        t.resting = vec![Resting { ticket: 9, symbol: "XAUUSD".into(), buy: true, volume: 0.1, price: 1900.0, magic: MAGIC, ..Default::default() }];
        t.specs.insert("XAUUSD".into(), Spec { name: "XAUUSD".into(), min: 0.01, max: 50.0, step: 0.01, ..Default::default() });
        t.prefs = Prefs { one_click_login: 7, agent_trade: true, agent_max_lots: 1.0, rules_login: 7, ..Default::default() };
        t.held = false;
        (t.ticket, t.bulk) = (None, None);
        t.after.clear();
        t.batches.clear();
        t.sent.clear();
        self.app.books.insert(Symbol::new(Source::Mt5, "XAUUSD"), (2000.0, 2000.5));
        self.orders();
    }

    fn orders(&mut self) -> usize {
        self.sent.try_iter().filter(|m| matches!(m, Msg::Order(..))).count()
    }

    /// One frame with these events, as the window runs it.
    fn frame(&mut self, events: Vec<egui::Event>) {
        use eframe::App as _;
        let mut raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 880.0))), events, ..Default::default() };
        let mut frame = eframe::Frame::_new_kittest();
        self.app.raw_input_hook(&self.ctx, &mut raw);
        self.app.logic(&self.ctx, &mut frame);
        let app = &mut self.app;
        self.ctx.clone().run_ui(raw, |ui| app.ui(ui, &mut frame)).textures_delta.clear();
    }

    fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        let down = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.frame(vec![down(true)]);
        self.frame(vec![down(false)]);
    }

    fn pin(&mut self, pin: &str) {
        self.frame(vec![egui::Event::Text(pin.into())]);
        self.key(egui::Key::Enter, egui::Modifiers::NONE);
    }

    fn press(&mut self, at: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        self.frame(vec![egui::Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![]);
    }
}

type Path = (&'static str, fn(&mut App));

fn gold() -> String {
    "XAUUSD".into()
}

/// By the person or an agent. The chart, the pad, the menus, the tables and the drags all ask
/// through `request`; the boxes confirm through `send_order`, `send_stops` and `send_bulk`.
const ASKED: [Path; 29] = [
    ("open", |a| _ = a.request(Ask::Open { symbol: gold(), buy: true, volume: None, sl: 0.0, tp: 0.0, deviation: None })),
    ("pending", |a| _ = a.request(Ask::Pending { symbol: gold(), buy: true, stop: false, volume: 0.1, price: 1900.0, sl: 0.0, tp: 0.0 })),
    ("cancel", |a| _ = a.request(Ask::Cancel(9))),
    ("move", |a| _ = a.request(Ask::Move { ticket: 9, price: 1910.0, stop: false })),
    ("close", |a| _ = a.request(Ask::Close(1))),
    ("reverse", |a| _ = a.request(Ask::Reverse(vec![1]))),
    ("close many", |a| _ = a.request(Ask::CloseMany(vec![1, 2]))),
    ("drop stop", |a| _ = a.request(Ask::Drop { tickets: vec![1], stop: true })),
    ("modify", |a| _ = a.request(Ask::Modify { ticket: 1, sl: 1990.0, tp: 0.0 })),
    ("stops", |a| _ = a.request(Ask::Stops { tickets: vec![1, 2], sl: Some(1990.0), tp: None })),
    ("box confirmed", |a| _ = a.send_order(Order::Market { symbol: gold(), buy: true, volume: 0.1, sl: 0.0, tp: 0.0, deviation: None })),
    ("stops confirmed", |a| a.send_stops(&[(1, 1990.0, 0.0)])),
    ("bulk confirmed", |a| {
        let all = a.trade.positions.clone();
        a.send_bulk(&all, Bulk::CloseAll);
    }),
    ("close all", |a| a.open_bulk(Bulk::CloseAll)),
    ("close profit", |a| a.open_bulk(Bulk::CloseProfit)),
    ("close loss", |a| a.open_bulk(Bulk::CloseLoss)),
    ("half", |a| a.open_bulk(Bulk::Half)),
    ("bulk reverse", |a| a.open_bulk(Bulk::Reverse)),
    ("breakeven", |a| a.open_bulk(Bulk::Breakeven)),
    ("posted", |a| _ = a.post(Order::Close { ticket: 1, volume: 0.0 })),
    ("agent buys", |a| _ = a.agent_trade(&json!({"action": "buy", "symbol": "XAUUSD", "volume": 0.1}))),
    ("agent sells", |a| _ = a.agent_trade(&json!({"action": "sell", "symbol": "XAUUSD", "volume": 0.1}))),
    ("agent closes", |a| _ = a.agent_trade(&json!({"action": "close", "ticket": 1}))),
    ("agent modifies", |a| _ = a.agent_trade(&json!({"action": "modify", "ticket": 1, "sl": 1990.0}))),
    ("agent places", |a| _ = a.agent_pending(&json!({"action": "place", "symbol": "XAUUSD", "side": "buy", "price": 1900.0, "volume": 0.1}))),
    ("agent cancels", |a| _ = a.agent_pending(&json!({"action": "cancel", "ticket": 9}))),
    ("agent closes all", |a| _ = a.agent_positions(&json!({"action": "close_all"}))),
    ("agent halves", |a| _ = a.agent_positions(&json!({"action": "half"}))),
    ("agent reverses", |a| _ = a.agent_positions(&json!({"action": "reverse"}))),
];

/// The closing rules the person set before.
const RULES: [Path; 3] = [
    ("loss limit", |a| {
        a.trade.prefs.loss_limit = 5.0;
        a.trade.account.as_mut().unwrap().day_closed = -100.0;
        a.guard();
    }),
    ("profit target", |a| {
        a.trade.prefs.profit_target = 5.0;
        a.guard();
    }),
    ("split target", |a| {
        a.trade.prefs.splits.insert(1, Split { volume: 0.3, levels: vec![2005.0, 2050.0] });
        a.guard();
    }),
];

#[test]
fn no_order_leaves_by_any_path_with_trading_off_or_locked() {
    let mut r = rig("paths");
    for (name, act) in ASKED {
        r.fresh();
        act(&mut r.app);
        assert!(r.orders() > 0, "{name} sends nothing even when it may");
        for (why, trading, held) in [("off", false, false), ("locked", true, true), ("both", false, true)] {
            r.fresh();
            r.app.trade.prefs.mt5.trading = trading;
            r.app.trade.held = held;
            act(&mut r.app);
            assert_eq!(r.orders(), 0, "{name} with trading {why}");
            assert!(r.app.trade.ticket.is_none() && r.app.trade.batches.is_empty(), "{name} leaves something to confirm, {why}");
        }
    }
    for (name, act) in RULES {
        for (trading, held, goes) in [(true, false, true), (true, true, true), (false, false, false), (false, true, false)] {
            r.fresh();
            r.app.trade.prefs.mt5.trading = trading;
            r.app.trade.held = held;
            act(&mut r.app);
            assert_eq!(r.orders() > 0, goes, "{name}: trading {trading}, locked {held}");
        }
    }
}

#[test]
fn the_second_half_of_a_reverse_stops_too() {
    let mut r = rig("reverse");
    for (trading, held) in [(false, false), (true, true)] {
        r.fresh();
        r.app.open_bulk(Bulk::Reverse);
        assert_eq!(r.orders(), 2);
        r.app.trade.prefs.mt5.trading = trading;
        r.app.trade.held = held;
        let ids: Vec<u64> = r.app.trade.after.keys().copied().collect();
        for id in ids {
            r.app.traded(id, true, "");
        }
        assert_eq!(r.orders(), 0);
        assert!(r.app.toast.as_ref().is_some_and(|t| t.0.contains("closed, but not opened the other way")));
    }
}

#[test]
fn the_last_gate_holds_by_itself() {
    use openview::mt5::{LOCKED, TRADING_OFF};
    let (mut feeds, sent) = Feeds::probe();
    let orders = [
        Order::Market { symbol: gold(), buy: true, volume: 0.1, sl: 0.0, tp: 0.0, deviation: None },
        Order::Close { ticket: 1, volume: 0.0 },
        Order::Modify { ticket: 1, sl: 0.0, tp: 0.0 },
        Order::Pending { symbol: gold(), buy: true, stop: false, volume: 0.1, price: 1.0, sl: 0.0, tp: 0.0 },
        Order::Cancel { ticket: 1 },
        Order::Move { ticket: 1, price: 1.0, stop: false },
    ];
    for o in orders {
        let mut sends = |trading: bool, locked: bool, by: By| {
            feeds.guard(Gate { mt5: Switches { charts: true, trading }, locked });
            let answer = feeds.order(o.clone(), by, (7, String::new()));
            (answer.err(), sent.try_iter().filter(|m| matches!(m, Msg::Order(..))).count())
        };
        assert_eq!(sends(true, false, By::Person), (None, 1));
        assert_eq!(sends(true, true, By::Rule), (None, 1));
        assert_eq!(sends(true, true, By::Person), (Some(LOCKED), 0));
        for by in [By::Person, By::Rule] {
            assert_eq!(sends(false, false, by), (Some(TRADING_OFF), 0));
        }
    }
}

#[test]
fn locked_for_trading_only_the_charts_stay_in_use_and_no_order_goes() {
    let mut r = rig("lock-trading");
    r.fresh();
    r.frame(vec![]);
    let ctx = r.ctx.clone();
    r.app.press_lock(&ctx);
    r.pin("482139");
    r.pin("482139");
    r.app.guard.set_trading_only(true);
    r.app.press_lock(&ctx);
    r.frame(vec![]);
    assert!(r.app.guard.on() && !r.app.guard.full() && !r.app.guard.covers());
    // The charts take keys; orders, the account and an agent's trading do not go.
    r.key(egui::Key::T, egui::Modifiers::ALT);
    assert_eq!(r.app.tool, Some(Tool::Trend));
    assert!(r.app.trade.held && r.app.trade.blocked() == Some(openview::mt5::LOCKED));
    assert!(r.app.switch_account(7, "Demo").is_err());
    assert!(r.app.guard.asking(), "what is locked asks for the PIN");
    assert!(r.app.guard.refuses("trade").is_some() && r.app.guard.refuses("set_chart").is_none());
    r.pin("482139");
    assert!(!r.app.guard.on());
    assert_eq!(r.orders(), 0);
    // The choice stays with a new PIN.
    assert!(openview::lock::Lock::load(&r.app.path).trading_only());
}

#[test]
fn locked_it_shows_the_charts_and_takes_nothing_but_the_pin() {
    let mut r = rig("lock");
    r.fresh();
    r.frame(vec![]);
    let ctx = r.ctx.clone();
    // Before the first PIN the padlock asks for one, twice.
    r.app.press_lock(&ctx);
    r.pin("482139");
    r.pin("482140");
    assert!(!r.app.guard.on(), "the two were not the same");
    r.pin("482139");
    assert!(!r.app.guard.on());
    r.pin("482139");
    assert!(r.app.guard.on());
    assert!(!r.app.guard.covers() || r.app.typed_tf.is_empty(), "the PIN went to nothing else");
    let before = serde_json::to_string(&r.app.state).unwrap();
    // Keys, shortcuts, typing, the wheel, and presses all over the window.
    for k in [egui::Key::T, egui::Key::H, egui::Key::L, egui::Key::P] {
        r.key(k, egui::Modifiers::ALT);
    }
    r.key(egui::Key::K, egui::Modifiers::CTRL);
    r.key(egui::Key::Delete, egui::Modifiers::NONE);
    r.frame(vec![egui::Event::Text("btc".into())]);
    let bars = r.app.views[0].bar_w_to;
    r.frame(vec![
        egui::Event::PointerMoved(pos2(600.0, 400.0)),
        egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, 200.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: egui::Modifiers::NONE },
    ]);
    for x in (20..1440).step_by(142) {
        for y in [18.0, 60.0, 300.0, 620.0, 868.0] {
            r.press(pos2(x as f32, y));
        }
    }
    assert!(r.app.guard.on());
    assert_eq!(r.app.open_dialogs(), 0);
    assert!(r.app.tool.is_none() && r.app.picking.is_none() && r.app.typed_tf.is_empty() && r.app.views[0].bar_w_to == bars);
    assert_eq!(serde_json::to_string(&r.app.state).unwrap(), before);
    assert_eq!(r.orders(), 0);
    // An agent may look, and nothing more.
    assert!(["trade", "pending", "positions", "set_chart", "settings", "draw", "undo"].iter().all(|t| r.app.guard.refuses(t).is_some()));
    assert!(r.app.guard.refuses("get_chart").is_none());
    // Still locked in an app started again.
    assert!(openview::lock::Lock::load(&r.app.path).on());
    // The wrong PIN, then the right one.
    r.pin("111111");
    assert!(r.app.guard.on());
    r.pin("482139");
    assert!(!r.app.guard.on() && !openview::lock::Lock::load(&r.app.path).on());
    r.key(egui::Key::T, egui::Modifiers::ALT);
    assert_eq!(r.app.tool, Some(Tool::Trend), "the app takes keys again");
}

#[test]
fn charts_off_shows_no_metatrader_price() {
    let mut r = rig("charts");
    r.fresh();
    let gold = Symbol::new(Source::Mt5, "XAUUSD");
    let coin = Symbol::new(Source::Binance, "BTCUSDT");
    let bar = Bar { t: 60, o: 1.0, h: 1.0, l: 1.0, c: 1.0, v: 1.0 };
    for s in [&gold, &coin] {
        r.app.bars.insert((s.clone(), 0), vec![bar]);
        r.app.quotes.insert(s.clone(), (1.0, 0.0));
    }
    r.app.trade.prefs.mt5.charts = false;
    r.app.switches();
    assert!(!r.app.bars.contains_key(&(gold.clone(), 0)) && !r.app.quotes.contains_key(&gold) && r.app.books.is_empty());
    assert!(r.app.bars.contains_key(&(coin.clone(), 0)) && r.app.quotes.contains_key(&coin));
    assert!(r.app.unwanted(&Event::History((gold.clone(), 0), vec![bar])) && r.app.unwanted(&Event::Quote(gold.clone(), 1.0, 0.0)));
    assert!(!r.app.unwanted(&Event::Quote(coin, 1.0, 0.0)) && !r.app.unwanted(&Event::Positions(Vec::new())));
    // Trading goes on.
    r.app.request(Ask::Close(1)).unwrap();
    assert_eq!(r.orders(), 1);
}

#[test]
fn closing_the_stops_box_unsent_says_the_stop_was_not_set() {
    let mut r = rig("unsent");
    r.fresh();
    r.app.trade.prefs.one_click_login = 0;
    r.app.request(Ask::Stops { tickets: vec![1], sl: Some(1990.0), tp: None }).unwrap();
    r.app.drop_edit();
    assert!(r.app.toast.as_ref().is_some_and(|t| t.0.contains("not changed")));
    assert_eq!(r.orders(), 0);
}

#[test]
fn an_empty_positions_panel_folds_by_itself() {
    let mut r = rig("fold");
    r.fresh();
    r.app.state.folded.trade = false;
    assert!(!r.app.trade_shut(), "two open positions");
    r.app.trade.positions.clear();
    assert!(r.app.trade_shut());
    r.app.trade.peek = true;
    assert!(!r.app.trade_shut(), "unfolded by hand");
    r.app.trade.peek = false;
    r.app.trade.tab = crate::app::trade::positions::Tab::Closed;
    assert!(!r.app.trade_shut(), "Closed says why it is empty");
}

#[test]
fn one_escape_closes_news_and_settings() {
    let mut r = rig("escape");
    for news in [true, false] {
        if news {
            r.app.news_open = true;
        } else {
            r.app.settings = Some(0);
        }
        r.frame(Vec::new());
        r.frame(Vec::new());
        r.key(egui::Key::Escape, egui::Modifiers::NONE);
        assert!(!r.app.news_open && r.app.settings.is_none(), "news: {news}");
    }
}
