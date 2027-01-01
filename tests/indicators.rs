use openview::core::{synthetic, Bar};
use openview::indicators::luxalgo_smc::{GAPS, INTERNAL, LEVELS, SMART, SWING, ZONES};
use openview::indicators::{by_id, inputs, needs, run_with, specs, Art, Output, Zone, ALL};
use std::collections::HashSet;

/// Every series that TA-Lib also implements must match it bar for bar.
#[test]
fn matches_talib_reference() {
    let data: serde_json::Value = serde_json::from_str(include_str!("reference.json")).unwrap();
    let bars: Vec<Bar> = data["bars"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let f = |i: usize| r[i].as_f64().unwrap();
            Bar { t: f(0) as i64, o: f(1), h: f(2), l: f(3), c: f(4), v: f(5) }
        })
        .collect();
    let mut failures = Vec::new();
    for (key, want) in data["series"].as_object().unwrap() {
        let (id, plot) = key.split_once('/').unwrap();
        let ind = by_id(id).unwrap_or_else(|| panic!("missing indicator {id}"));
        // TA-Lib's STOCH is the slow one (%K smoothed by 3); ours defaults to TradingView's 1.
        // The reference holds SMA and EMA at 20; TradingView's default is 9.
        let params = match id {
            "stoch" => vec![14.0, 3.0, 3.0],
            "sma" | "ema" => vec![20.0],
            _ => ind.defaults(),
        };
        let got = &ind.run(&bars, &params).plots[plot.parse::<usize>().unwrap()].values;
        let want = want.as_array().unwrap();
        let tail = &got[got.len() - want.len()..];
        for (i, (g, w)) in tail.iter().zip(want).enumerate() {
            let Some(w) = w.as_f64() else { continue };
            if !((g - w).abs() <= 1e-6 * w.abs().max(1.0)) {
                failures.push(format!("{key} at {i}: got {g}, want {w}"));
                break;
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn every_indicator_is_unique_and_survives_any_input() {
    assert!(ALL.len() >= 100, "only {}", ALL.len());
    let mut ids = HashSet::new();
    let long = synthetic(600, 900, 1_700_000_000, 2000.0, 3);
    let flat = vec![Bar { t: 0, o: 1.0, h: 1.0, l: 1.0, c: 1.0, v: 0.0 }; 40];
    for ind in ALL {
        assert!(ids.insert(ind.id), "duplicate id {}", ind.id);
        for bars in [&long[..], &long[..1], &long[..3], &long[..0], &flat[..]] {
            for params in [ind.defaults(), vec![1.0; 4], vec![5000.0; 4], vec![-1.0, f64::NAN]] {
                let out = ind.run(bars, &params);
                for p in &out.plots {
                    assert_eq!(p.values.len(), bars.len(), "{}", ind.id);
                }
                for z in out.zones.iter().chain(&out.marks) {
                    assert!(z.start <= z.end && z.end < bars.len() && z.top >= z.bottom, "{}", ind.id);
                }
            }
        }
        let out = ind.run(&long, &ind.defaults());
        let drawn = out.plots.iter().any(|p| p.values.iter().any(|v| v.is_finite())) || !out.zones.is_empty() || !out.art.is_empty();
        assert!(drawn, "{} draws nothing", ind.id);
    }
}

/// Smart Money Concepts with only the switches named here on.
fn only(on: &[(&str, &str, f64)]) -> Vec<f64> {
    let specs = specs("smc").unwrap();
    let mut v = by_id("smc").unwrap().defaults();
    for (s, v) in specs.iter().zip(&mut v) {
        if s.kind == inputs::Kind::Switch {
            *v = 0.0;
        }
    }
    for (group, name, to) in on {
        inputs::set(specs, &mut v, group, name, *to);
    }
    v
}

fn marks(bars: &[Bar], params: &[f64], label: &str) -> Vec<Zone> {
    by_id("smc").unwrap().run(bars, params).marks.into_iter().filter(|z| z.label == label).collect()
}

fn texts(o: &Output) -> Vec<String> {
    o.art.iter().filter_map(|a| if let Art::Text { text, .. } = a { Some(text.clone()) } else { None }).collect()
}

#[test]
fn fair_value_gaps() {
    let bar = |t: i64, o: f64, h: f64, l: f64, c: f64| Bar { t: t * 60, o, h, l, c, v: 1.0 };
    // Quiet candles first: a gap counts only when its middle candle is big for this chart.
    let mut gap: Vec<Bar> = (0..6).map(|t| bar(t, 10.0, 10.5, 9.5, 10.1)).collect();
    gap.extend([bar(6, 10.0, 11.0, 9.0, 10.5), bar(7, 11.0, 15.0, 11.0, 14.5), bar(8, 14.5, 16.0, 13.0, 15.0)]);
    let on = |auto: f64| only(&[(GAPS, "Fair Value Gaps", 1.0), (GAPS, "Auto Threshold", auto)]);
    let found = marks(&gap, &on(1.0), "FVG");
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].bottom, found[0].top, found[0].bullish, found[0].start), (11.0, 13.0, true, 7));
    // The same jump on a chart of big candles is not a gap, unless every one counts.
    let loud: Vec<Bar> = (0..6).map(|t| bar(t, 10.0, 20.0, 5.0, 19.0)).chain(gap[6..].iter().copied()).collect();
    assert!(marks(&loud, &on(1.0), "FVG").is_empty());
    assert_eq!(marks(&loud, &on(0.0), "FVG").len(), 1);
    // Three minutes of one price each make the same gap on the 3-minute timeframe.
    let slow: Vec<Bar> = gap.iter().flat_map(|x| (0..3).map(|k| Bar { t: x.t * 3 + k * 60, ..*x })).collect();
    let mut p = on(1.0);
    inputs::set(specs("smc").unwrap(), &mut p, GAPS, "Timeframe", 180.0);
    let found = marks(&slow, &p, "FVG");
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].bottom, found[0].top, found[0].start), (11.0, 13.0, 21));
}

#[test]
fn smart_money_concepts_parts_and_modes() {
    let bars = synthetic(1500, 3600, 1_700_000_000, 2600.0, 11);
    let smc = by_id("smc").unwrap();
    assert!(texts(&smc.run(&bars, &only(&[]))).is_empty() && smc.run(&bars, &only(&[])).marks.is_empty(), "all off draws nothing");

    let all = smc.run(&bars, &smc.defaults());
    for z in all.marks.iter().filter(|z| matches!(z.label, "BOS" | "CHoCH")) {
        assert!(if z.bullish { bars[z.end].c > z.top } else { bars[z.end].c < z.top }, "a break needs a close beyond the level");
    }
    let written = texts(&all);
    for part in ["BOS", "CHoCH"] {
        assert!(written.iter().any(|t| t == part), "{part}");
    }
    assert!(written.iter().any(|t| t.ends_with(" High")) && written.iter().any(|t| t.ends_with(" Low")), "strong and weak extremes");
    assert!((1..=5).contains(&all.marks.iter().filter(|z| z.label == "OB").count()));

    // Only CHoCH.
    let turns = texts(&smc.run(&bars, &only(&[(INTERNAL, "Show Internal Structure", 1.0), (INTERNAL, "Bullish Structure", 2.0), (INTERNAL, "Bearish Structure", 2.0)])));
    assert!(!turns.is_empty() && turns.iter().all(|t| t == "CHoCH"));
    // Present keeps one of each kind and side.
    let now = only(&[(SMART, "Mode", 1.0), (INTERNAL, "Show Internal Structure", 1.0), (SWING, "Show Swing Structure", 1.0), (SWING, "Show Swings Points", 1.0)]);
    assert!((3..=6).contains(&texts(&smc.run(&bars, &now)).len()));
    let points = texts(&smc.run(&bars, &only(&[(SWING, "Show Swings Points", 1.0), (SWING, "Swings length", 10.0)])));
    assert!(points.iter().all(|t| ["HH", "HL", "LH", "LL"].contains(&t.as_str())) && points.len() > 10);
    // The confluence filter only takes breaks away.
    let count = |f: f64| texts(&smc.run(&bars, &only(&[(INTERNAL, "Show Internal Structure", 1.0), (INTERNAL, "Confluence Filter", f)]))).len();
    assert!(count(1.0) < count(0.0) && count(1.0) > 0);

    let zones = smc.run(&bars, &only(&[(ZONES, "Premium/Discount Zones", 1.0)]));
    assert_eq!(texts(&zones), ["Premium", "Equilibrium", "Discount"]);
    let z = |n: &str| zones.marks.iter().find(|z| z.label == n).unwrap().clone();
    let (top, bottom) = (z("Premium").top, z("Discount").bottom);
    assert!((z("Premium").bottom - (0.95 * top + 0.05 * bottom)).abs() < 1e-9 && (z("Equilibrium").top - (0.525 * top + 0.475 * bottom)).abs() < 1e-9);

    let coloured = smc.run(&bars, &only(&[(SMART, "Color Candles", 1.0), (SMART, "Style", 1.0)]));
    let Some(Art::Candles(c)) = coloured.art.iter().find(|a| matches!(a, Art::Candles(_))) else { panic!("candles") };
    assert!(c.len() == bars.len() && c.contains(&Some([178, 181, 190, 255])) && c.contains(&Some([93, 96, 107, 255])));
}

#[test]
fn smart_money_concepts_daily_high_and_low() {
    let bars = synthetic(200, 3600, 1_700_006_400, 2600.0, 5);
    let p = only(&[(LEVELS, "Daily", 1.0), (LEVELS, "Daily line", 1.0)]);
    let o = by_id("smc").unwrap().run(&bars, &p);
    assert_eq!(texts(&o), ["PDH", "PDL"]);
    let today = bars.last().unwrap().t.div_euclid(86_400);
    let before: Vec<&Bar> = bars.iter().filter(|b| b.t.div_euclid(86_400) == today - 1).collect();
    let high = before.iter().map(|b| b.h).fold(f64::MIN, f64::max);
    let Some(Art::Line { a, dash, .. }) = o.art.iter().find(|a| matches!(a, Art::Line { .. })) else { panic!("line") };
    assert!(a.1 == high && *dash == 1 && bars[a.0 as usize].h == high);
    // Own daily candles, where loaded, are what counts.
    assert_eq!(needs("smc", &p), [10]);
    let own: Vec<Bar> = (-1..=1).map(|k| Bar { t: (today + k) * 86_400, o: 1.0, h: 9000.0, l: 1.0, c: 1.0, v: 1.0 }).collect();
    let o = run_with("smc", &bars, &p, &[(86_400, &own)]).unwrap();
    assert!(o.art.iter().any(|a| matches!(a, Art::Line { a, .. } if a.1 == 9000.0)));
    // A weekly chart has no daily levels.
    let weeks = synthetic(200, 604_800, 1_700_006_400, 2600.0, 5);
    assert!(texts(&by_id("smc").unwrap().run(&weeks, &p)).is_empty());
}

#[test]
fn auto_fib_levels_labels_and_reverse() {
    let bars = synthetic(400, 3600, 1_700_000_000, 2600.0, 5);
    let fib = by_id("autofib").unwrap();
    let specs = specs("autofib").unwrap();
    let o = fib.run(&bars, &fib.defaults());
    let (_, _, from, to) = openview::overlays::swing_fib(&bars, 3.0, 10).unwrap();
    // Smallest first: 0 at the swing's end, 1 at its start; 11 of the 22 levels are on.
    let labels = texts(&o);
    assert_eq!(labels.len(), 11);
    assert_eq!((labels[0].clone(), labels[6].clone()), (format!("0({to:.2})"), format!("1({from:.2})")));
    assert_eq!(o.art.iter().filter(|a| matches!(a, Art::Box { fill: Some([.., 38]), .. })).count(), 10, "85% clear bands");
    let mut p = fib.defaults();
    for (name, to) in [("Reverse", 1.0), ("Format", 1.0), ("Fill between the lines", 0.0), ("Show Prices", 0.0)] {
        let group = specs.iter().find(|s| s.name == name).unwrap().group;
        inputs::set(specs, &mut p, group, name, to);
    }
    let o = fib.run(&bars, &p);
    assert_eq!(texts(&o)[..3], ["0%", "23.6%", "38.2%"]);
    assert!(o.marks[0].top == from && !o.art.iter().any(|a| matches!(a, Art::Box { .. })));
    let ext = by_id("autofib_ext").unwrap().run(&bars, &fib.defaults());
    let (_, a, b, c) = openview::overlays::swing_ext(&bars, 3.0, 10).unwrap();
    let one = ext.marks.iter().find(|z| z.label == "1").unwrap().top;
    assert!((one - (c + b - a)).abs() < 1e-9);
}

#[test]
fn crossover_on_a_higher_timeframe() {
    let bars = synthetic(400, 3600, 1_700_006_400, 2600.0, 5);
    let run = |wait: f64| by_id("sma_cross").unwrap().run(&bars, &[2.0, 3.0, 86_400.0, wait]);
    let closes: Vec<(usize, f64)> = (0..bars.len()).filter(|&i| i + 1 == bars.len() || bars[i + 1].t.div_euclid(86_400) != bars[i].t.div_euclid(86_400)).map(|i| (i, bars[i].c)).collect();
    let o = run(1.0);
    let got: Vec<usize> = (0..bars.len()).filter(|&i| o.plots[0].values[i].is_finite()).collect();
    assert_eq!(got, closes[1..closes.len() - 1].iter().map(|c| c.0).collect::<Vec<_>>(), "a value where a day ends, none for today");
    assert_eq!(o.plots[0].values[closes[1].0], (closes[0].1 + closes[1].1) / 2.0);
    assert!(run(0.0).plots[0].values[bars.len() - 1].is_finite());
}
