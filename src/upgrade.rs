//! Setups saved by older versions, brought to the indicators of this one: Break of Structure,
//! Order Blocks, Fair Value Gaps and the old Smart Money Concept became "Smart Money Concepts
//! [LuxAlgo]"; the chart-wide "Structure and zones" switches became settings of the indicators
//! they belong to. What was on the chart stays, in the look it had.

use crate::indicators::inputs::{pack, set, Spec};
use crate::indicators::luxalgo_smc::{self as smc, SPECS as SMC};
use crate::indicators::{auto_fib, msb, whole};
use crate::smc::{FibStyle, Item, Levels, Old};
use crate::state::{PlotStyle, State, Study};

/// Ids that are now part of "smc".
const MERGED: [&str; 3] = ["bos", "orderblocks", "fvg"];

/// An id older versions had and this one replaces.
pub fn retired(id: &str) -> bool {
    MERGED.contains(&id)
}

const FAINT: u8 = 61;

/// Smart Money Concepts with nothing on, in the colours OpenView drew these parts in: green and
/// magenta blocks, blue and orange gaps that run to the right edge.
fn quiet() -> Vec<f64> {
    let mut v = whole("smc", &[]);
    let mut put = |group: &str, name: &str, to: f64| set(&SMC, &mut v, group, name, to);
    for (group, name) in [(smc::INTERNAL, "Show Internal Structure"), (smc::SWING, "Show Swing Structure"), (smc::SWING, "Show Strong/Weak High/Low"), (smc::BLOCKS, "Internal Order Blocks"), (smc::EQUAL, "Equal High/Low")] {
        put(group, name, 0.0);
    }
    for (name, c) in [("Internal Bullish OB", [76, 175, 80, FAINT]), ("Internal Bearish OB", [240, 98, 146, FAINT]), ("Bullish OB", [27, 94, 32, 115]), ("Bearish OB", [136, 14, 79, 115])] {
        put(smc::BLOCKS, name, pack(c));
    }
    put(smc::GAPS, "Bullish FVG", pack([41, 98, 255, FAINT]));
    put(smc::GAPS, "Bearish FVG", pack([255, 152, 0, FAINT]));
    put(smc::GAPS, "Extend FVG", 5000.0);
    v
}

/// Whether a switch saved as 1 on, 2 off is on; missing is on.
fn on(p: &[f64], k: usize) -> bool {
    p.get(k).is_none_or(|v| *v < 1.5)
}

fn or(p: &[f64], k: usize, standard: f64) -> f64 {
    p.get(k).copied().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(standard)
}

/// Switch on in `v` what the older study `s` drew. True for one that was replaced.
fn absorb(v: &mut [f64], s: &Study) {
    let p = &s.params;
    let mut put = |group: &str, name: &str, to: f64| set(&SMC, v, group, name, to);
    let mut structure = |internal: bool, swing: bool, len: f64| {
        if internal {
            put(smc::INTERNAL, "Show Internal Structure", 1.0);
        }
        if swing {
            put(smc::SWING, "Show Swing Structure", 1.0);
        }
        put(smc::SWING, "Swings length", len.clamp(10.0, 500.0));
    };
    match s.id.as_str() {
        "bos" => structure(true, true, or(p, 1, 50.0)),
        "smc" => structure(on(p, 0), on(p, 2), or(p, 3, 50.0)),
        _ => {}
    }
    let mut blocks = |internal: Option<f64>, swing: Option<f64>, filter: f64, mitigation: f64| {
        for (count, show, shown) in [(internal, "Internal Order Blocks", "Internal blocks shown"), (swing, "Swing Order Blocks", "Swing blocks shown")] {
            if let Some(n) = count {
                put(smc::BLOCKS, show, 1.0);
                put(smc::BLOCKS, shown, n.clamp(1.0, 20.0));
            }
        }
        put(smc::BLOCKS, "Order Block Filter", if filter < 1.5 { 0.0 } else { 1.0 });
        put(smc::BLOCKS, "Order Block Mitigation", if mitigation < 1.5 { 1.0 } else { 0.0 });
    };
    match s.id.as_str() {
        // Before swing blocks came the second number was how many to show, with nothing after it.
        "orderblocks" => blocks(Some(or(p, 1, 5.0)), (p.len() > 2).then(|| or(p, 2, 5.0)), or(p, 4, 1.0), or(p, 5, 1.0)),
        "smc" => blocks(on(p, 4).then(|| or(p, 5, 5.0)), on(p, 6).then(|| or(p, 7, 5.0)), or(p, 8, 1.0), or(p, 9, 1.0)),
        _ => {}
    }
    let mut gaps = |auto: bool, extend: f64| {
        put(smc::GAPS, "Fair Value Gaps", 1.0);
        put(smc::GAPS, "Auto Threshold", f64::from(u8::from(auto)));
        put(smc::GAPS, "Extend FVG", extend);
    };
    match s.id.as_str() {
        "fvg" => gaps(on(p, 2), or(p, 1, 5000.0)),
        "smc" if on(p, 13) => gaps(on(p, 14), or(p, 15, 5000.0)),
        _ => {}
    }
    if s.id == "smc" && on(p, 10) {
        put(smc::EQUAL, "Equal High/Low", 1.0);
        put(smc::EQUAL, "Bars Confirmation", or(p, 11, 3.0));
        put(smc::EQUAL, "Threshold", or(p, 12, 0.1).min(0.5));
    }
}

/// MSB-OB in the colours of the person's TradingView setup, which it had here before.
fn own_msb(len: f64, fib: f64, zigzag: bool, delete: bool) -> Vec<f64> {
    let mut v = whole("msb_ob", &[]);
    let mut put = |group: &str, name: &str, to: f64| set(&msb::SPECS, &mut v, group, name, to);
    put(msb::SETTINGS, "ZigZag Length", len);
    put(msb::SETTINGS, "Show Zigzag", f64::from(u8::from(zigzag)));
    put(msb::SETTINGS, "Fib Factor for breakout confirmation", fib);
    put(msb::SETTINGS, "Text Size", 2.0);
    put(msb::SETTINGS, "Delete Old/Broken Boxes", f64::from(u8::from(delete)));
    let (white, black) = ([255, 255, 255, 255], [0, 0, 0, 255]);
    for (group, fill, ink) in [(msb::BU_OB, [62, 141, 96, 200], white), (msb::BE_OB, [174, 61, 127, 200], white), (msb::BU_BB, [153, 218, 184, 200], black), (msb::BE_BB, [246, 153, 208, 200], black)] {
        put(group, "Color", pack(fill));
        put(group, "Border Color", pack([fill[0], fill[1], fill[2], 0]));
        put(group, "Text Color", pack(ink));
    }
    v
}

/// The crossover's thick red and yellow lines.
fn cross_styles(styles: &mut Vec<PlotStyle>) {
    if styles.len() < 2 {
        styles.resize(2, PlotStyle::default());
    }
    for (s, c) in styles.iter_mut().zip([[232, 50, 60], [245, 194, 66]]) {
        s.color = s.color.or(Some(c));
        s.width = s.width.or(Some(2.6));
    }
}

/// An automatic Fibonacci set as the old chart-wide settings had it.
fn fib(id: &str, style: &FibStyle, deviation: f64, depth: f64, levels: &Levels) -> Study {
    let mut v = whole(id, &[]);
    let mut put = |group: &str, name: &str, to: f64| set(&auto_fib::SPECS, &mut v, group, name, to);
    let flag = |b: bool| f64::from(u8::from(b));
    put(auto_fib::SETTINGS, "Deviation", deviation);
    put(auto_fib::SETTINGS, "Depth", depth);
    put(auto_fib::SETTINGS, "Reverse", flag(style.reverse));
    put(auto_fib::SETTINGS, "Extend", flag(style.extend_left) + 2.0 * flag(style.extend_right));
    put(auto_fib::SETTINGS, "Show Prices", flag(style.value));
    put(auto_fib::SETTINGS, "Show Levels", flag(style.ratio));
    put(auto_fib::SETTINGS, "Labels Position", flag(!style.left));
    put(auto_fib::MORE, "Fill between the lines", flag(style.fill));
    put(auto_fib::MORE, "One line colour", flag(style.plain));
    put(auto_fib::MORE, "Swing line", flag(style.trend));
    for l in levels {
        auto_fib::set_level(&mut v, l.ratio, if id == "autofib" { l.on } else { l.ext }, l.color);
    }
    Study::new(id, v)
}

fn as_drawn(style: Option<FibStyle>, moved: bool, extension: bool) -> FibStyle {
    // The look of the person's TradingView chart: labels at the right; the retracement in one
    // colour with no fill, the extension in level colours with one.
    let own = FibStyle { fill: extension, plain: !extension, ..FibStyle::default() };
    let mut s = style.unwrap_or(own);
    s.left &= moved;
    s
}

/// The studies of one chart.
pub fn studies(list: &mut Vec<Study>) {
    pane(list, &Old::default(), &crate::smc::LEVELS);
}

fn pane(list: &mut Vec<Study>, old: &Old, levels: &Levels) {
    // The old Smart Money Concept had 22 settings, all of them unlike today's.
    let is_old = |s: &Study| retired(&s.id) || (s.id == "smc" && s.params.len() == 22);
    let shown = |i: Option<Item>| i.is_some_and(|i| i.on);
    let zones = shown(old.premium) || shown(old.equilibrium) || shown(old.discount);
    let global = shown(old.bos) || shown(old.choch) || shown(old.order_blocks) || shown(old.fvg) || shown(old.swings) || zones || shown(old.extremes);
    let (mut msb_too, mut sr_too) = (None, None);
    if list.iter().any(is_old) || (global && !list.iter().any(|s| s.id == "smc")) {
        // Hidden ones only count when nothing else is left to show.
        let any = global || list.iter().any(|s| is_old(s) && !s.off);
        let from: Vec<Study> = list.iter().filter(|s| is_old(s) && s.off != any).cloned().collect();
        let mut v = quiet();
        from.iter().for_each(|s| absorb(&mut v, s));
        // The old one held MSB-OB and the pivot levels too.
        if let Some(s) = from.iter().find(|s| s.id == "smc") {
            msb_too = on(&s.params, 16).then(|| own_msb(or(&s.params, 17, 9.0), or(&s.params, 18, 0.33).min(1.0), true, true));
            sr_too = on(&s.params, 19).then(|| vec![or(&s.params, 20, 2.0), 15.0, or(&s.params, 21, 3.0), 1.0, 1.0]);
        }
        let mut put = |group: &str, name: &str, to: f64| set(&SMC, &mut v, group, name, to);
        if global {
            if shown(old.bos) || shown(old.choch) {
                let only = if !shown(old.choch) { 1.0 } else if !shown(old.bos) { 2.0 } else { 0.0 };
                for (group, name) in [(smc::INTERNAL, "Show Internal Structure"), (smc::SWING, "Show Swing Structure")] {
                    put(group, name, 1.0);
                    put(group, "Bullish Structure", only);
                    put(group, "Bearish Structure", only);
                }
            }
            if let Some(len) = old.swing_structure_len {
                put(smc::SWING, "Swings length", (len as f64).clamp(10.0, 500.0));
            }
            if shown(old.order_blocks) {
                put(smc::BLOCKS, "Internal Order Blocks", 1.0);
                put(smc::BLOCKS, "Internal blocks shown", (old.ob_show.unwrap_or(5) as f64).clamp(1.0, 20.0));
            }
            if shown(old.fvg) {
                put(smc::GAPS, "Fair Value Gaps", 1.0);
            }
            if shown(old.swings) {
                put(smc::SWING, "Show Swings Points", 1.0);
            }
            if shown(old.extremes) {
                put(smc::SWING, "Show Strong/Weak High/Low", 1.0);
            }
            if zones {
                put(smc::ZONES, "Premium/Discount Zones", 1.0);
                for (item, name) in [(old.premium, "Premium Zone"), (old.equilibrium, "Equilibrium Zone"), (old.discount, "Discount Zone")] {
                    if let Some(i) = item {
                        put(smc::ZONES, name, pack([i.color[0], i.color[1], i.color[2], if i.on { 255 } else { 0 }]));
                    }
                }
            }
        }
        let first = from.first().or_else(|| list.iter().find(|s| is_old(s)));
        let mut made = Study::new("smc", v);
        made.off = !any;
        // Hidden on a timeframe only where every one of them was.
        made.hidden_tfs = if from.is_empty() || global { 0 } else { from.iter().fold(u32::MAX, |a, s| a & s.hidden_tfs) };
        let at = first.and_then(|f| list.iter().position(|s| s == f)).map_or(list.len(), |at| at - list[..at].iter().filter(|s| is_old(s)).count());
        list.retain(|s| !is_old(s));
        list.insert(at.min(list.len()), made);
    }
    for (id, params) in [("msb_ob", msb_too), ("sr", sr_too)] {
        if let Some(p) = params.filter(|_| !list.iter().any(|s| s.id == id)) {
            list.push(Study::new(id, p));
        }
    }
    let moved = old.fib_labels_moved.unwrap_or(old.fib_style.is_none());
    let looks = [("autofib", old.fib, as_drawn(old.fib_style, moved, false)), ("autofib_ext", old.fib_ext, as_drawn(old.fib_ext_style, moved, true))];
    let (deviation, depth) = (old.fib_deviation.unwrap_or(3.0), old.fib_depth.unwrap_or(10) as f64);
    for (id, item, style) in looks {
        // A switch for the whole chart, not listed among its studies.
        if shown(item) && !list.iter().any(|s| s.id == id) {
            list.push(fib(id, &style, deviation, depth, levels));
        }
        for s in list.iter_mut().filter(|s| s.id == id && !s.params.is_empty() && s.params.len() <= 2) {
            s.params = fib(id, &style, or(&s.params, 0, 3.0), or(&s.params, 1, 10.0), levels).params;
        }
    }
    let wanted = [old.support, old.resistance, old.pivot];
    if wanted.iter().any(|i| shown(*i)) && !list.iter().any(|s| s.id == "sr") {
        let label = wanted.iter().any(|i| i.is_some_and(|i| i.on && i.label));
        let mut s = Study::new("sr", vec![2.0, 1.0, 3.0, 1.0, if label { 1.0 } else { 2.0 }]);
        // Their first colours were the chart's own; one the person chose stays.
        let first = [[20, 130, 170], [178, 40, 60], [240, 150, 20]];
        s.styles = wanted.iter().zip(first).map(|(i, c)| i.map_or(PlotStyle { hidden: true, ..Default::default() }, |i| PlotStyle { hidden: !i.on, color: Some(i.color).filter(|x| *x != c), width: Some(i.width).filter(|w| *w > 0.0), dash: i.dash })).collect();
        list.push(s);
    }
    for s in list.iter_mut() {
        match (s.id.as_str(), s.params.len()) {
            ("msb_ob", 1..=4) => s.params = own_msb(or(&s.params, 0, 9.0), or(&s.params, 1, 0.33).min(1.0), on(&s.params, 2), on(&s.params, 3)),
            ("sma_cross", 1..=2) => {
                cross_styles(&mut s.styles);
                s.params = whole("sma_cross", &s.params);
            }
            _ => {}
        }
        // Settings that came later take their defaults.
        if crate::indicators::specs(&s.id).is_some() {
            s.params = whole(&s.id, &s.params);
        }
    }
}

/// Everything saved: every chart of the open and the saved layouts, the starred and the
/// archived ones. Does nothing the second time.
pub fn state(s: &mut State) {
    let old = std::mem::take(&mut s.smc.old);
    let levels = s.smc.fib_levels;
    for layout in std::iter::once(&mut s.layout).chain(s.saved.values_mut()) {
        for p in &mut layout.panes {
            pane(&mut p.studies, &old, &levels);
        }
    }
    // The small table went with the old pivot switch.
    if let Some(pivot) = old.pivot {
        s.pivot_table &= pivot.on;
    }
    if s.favorites.iter().any(|f| retired(f)) {
        s.favorites.retain(|f| !retired(f));
        if !s.favorites.iter().any(|f| f == "smc") {
            s.favorites.push("smc".into());
        }
    }
    s.archive.retain(|id, _| !retired(id));
}

/// "Apply my daily setup": the person's TradingView chart.
pub fn daily_setup() -> Vec<Study> {
    let mut cross = Study::standard("sma_cross");
    cross_styles(&mut cross.styles);
    let mut v = quiet();
    let on: [(&[Spec], &str, &str); 5] = [(&SMC, smc::INTERNAL, "Show Internal Structure"), (&SMC, smc::SWING, "Show Swing Structure"), (&SMC, smc::SWING, "Show Strong/Weak High/Low"), (&SMC, smc::BLOCKS, "Internal Order Blocks"), (&SMC, smc::ZONES, "Premium/Discount Zones")];
    for (specs, group, name) in on {
        set(specs, &mut v, group, name, 1.0);
    }
    vec![cross, Study::standard("rsi"), Study::new("smc", v), fib("autofib", &as_drawn(None, true, false), 3.0, 10.0, &crate::smc::LEVELS), Study::standard("sr")]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::synthetic;
    use crate::indicators::by_id;

    fn value(s: &Study, group: &str, name: &str) -> f64 {
        s.params[SMC.iter().position(|x| x.group == group && x.name == name).unwrap()]
    }

    fn load(text: &str) -> State {
        let mut s: State = serde_json::from_str(text).unwrap();
        s.sanitize();
        s
    }

    #[test]
    fn old_indicators_become_the_luxalgo_one() {
        let mut s = load(
            r#"{"favorites":["fvg","rsi"],"layout":{"count":1,"panes":[{"studies":[
            {"id":"rsi","params":[14]},{"id":"bos","params":[5,40]},{"id":"fvg","params":[250,12,2]},
            {"id":"sma_cross","params":[9,21]},{"id":"orderblocks","params":[5,7,5,50,2,2],"off":true},{"id":"msb_ob","params":[11,0.5,2,1]}]}]}}"#,
        );
        let list = &s.layout.panes[0].studies;
        let ids: Vec<&str> = list.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["rsi", "smc", "sma_cross", "msb_ob"]);
        let l = &list[1];
        assert_eq!((value(l, smc::SWING, "Swings length"), value(l, smc::GAPS, "Extend FVG"), value(l, smc::GAPS, "Auto Threshold")), (40.0, 12.0, 0.0));
        assert_eq!((value(l, smc::GAPS, "Fair Value Gaps"), value(l, smc::BLOCKS, "Internal Order Blocks"), value(l, smc::EQUAL, "Equal High/Low")), (1.0, 0.0, 0.0), "hidden blocks stay off");
        assert_eq!(list[2].styles[0].color, Some([232, 50, 60]));
        assert_eq!(list[3].params[..5], [11.0, 0.0, 0.5, 2.0, 1.0]);
        assert_eq!(s.favorites, ["rsi", "smc"]);
        // Saved and opened again, nothing moves.
        let text = serde_json::to_string(&s).unwrap();
        assert!(!text.contains("order_blocks"));
        let again = load(&text);
        assert_eq!(again.layout.panes[0].studies, s.layout.panes[0].studies);
        // Every study here can run.
        let bars = synthetic(700, 900, 1_700_000_000, 2000.0, 3);
        for x in &s.layout.panes[0].studies {
            by_id(&x.id).unwrap().run(&bars, &x.params);
        }
        // All hidden: one hidden indicator.
        s.layout.panes[0].studies = vec![Study { off: true, ..Study::new("bos", vec![]) }];
        s.sanitize();
        assert!(s.layout.panes[0].studies[0].off);
    }

    #[test]
    fn the_old_smart_money_concept_keeps_its_parts() {
        let mut list = vec![Study::new("smc", vec![1.0, 5.0, 2.0, 50.0, 1.0, 5.0, 2.0, 5.0, 1.0, 1.0, 1.0, 3.0, 0.1, 2.0, 1.0, 5000.0, 1.0, 9.0, 0.33, 1.0, 7.0, 2.0])];
        studies(&mut list);
        assert_eq!(list.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["smc", "msb_ob", "sr"]);
        assert_eq!((value(&list[0], smc::INTERNAL, "Show Internal Structure"), value(&list[0], smc::SWING, "Show Swing Structure")), (1.0, 0.0));
        assert_eq!(list[1].params.len(), msb::SPECS.len());
        assert_eq!(list[2].params[..3], [7.0, 15.0, 2.0]);
    }

    #[test]
    fn chart_wide_switches_move_into_the_indicators() {
        let item = |on: bool| format!(r#"{{"on":{on},"label":true,"color":[1,2,3]}}"#);
        let s = load(&format!(
            r#"{{"layout":{{"count":1,"panes":[{{"studies":[]}}]}},"smc":{{"choch":{},"premium":{},"discount":{},"fib":{},"pivot":{},"support":{},"watermark":{},"fib_deviation":4.0}}}}"#,
            item(true), item(true), item(false), item(true), item(true), item(false), item(true)
        ));
        let list = &s.layout.panes[0].studies;
        assert_eq!(list.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["smc", "autofib", "sr"]);
        assert_eq!(value(&list[0], smc::SWING, "Bullish Structure"), 2.0, "only CHoCH");
        assert_eq!(value(&list[0], smc::ZONES, "Premium/Discount Zones"), 1.0);
        assert_eq!(list[1].params[0], 4.0);
        assert_eq!(list[2].styles.iter().map(|x| x.hidden).collect::<Vec<_>>(), [true, true, false]);
        assert!(s.smc.watermark.on && s.smc.old == Old::default());
    }

    #[test]
    fn new_ones_keep_the_scripts_defaults() {
        let mut list: Vec<Study> = ["smc", "msb_ob", "sma_cross", "autofib", "autofib_ext", "sr"].iter().map(|id| Study::standard(id)).collect();
        let before = list.clone();
        studies(&mut list);
        assert_eq!(list, before);
        for s in daily_setup() {
            assert_eq!(whole(&s.id, &s.params), s.params, "{}", s.id);
        }
    }
}
