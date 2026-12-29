use openview::core::{synthetic, Bar};
use openview::indicators::{by_id, ALL};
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
                for z in &out.zones {
                    assert!(z.start <= z.end && z.end < bars.len() && z.top >= z.bottom, "{}", ind.id);
                }
            }
        }
        let out = ind.run(&long, &ind.defaults());
        let drawn = out.plots.iter().any(|p| p.values.iter().any(|v| v.is_finite())) || !out.zones.is_empty() || !out.art.is_empty();
        // Every gap may be filled by the last bar.
        assert!(drawn || ind.id == "fvg", "{} draws nothing", ind.id);
    }
}

#[test]
fn structure_studies() {
    let bar = |t, o: f64, h: f64, l: f64, c: f64| Bar { t, o, h, l, c, v: 1.0 };
    // Quiet candles first: a gap counts only when its middle candle is big for this chart.
    let mut gap: Vec<Bar> = (0..6).map(|t| bar(t, 10.0, 10.5, 9.5, 10.1)).collect();
    gap.extend([bar(6, 10.0, 11.0, 9.0, 10.5), bar(7, 11.0, 15.0, 11.0, 14.5), bar(8, 14.5, 16.0, 13.0, 15.0)]);
    let fvg = by_id("fvg").unwrap().run(&gap, &[5.0]);
    assert_eq!(fvg.zones.len(), 1);
    assert_eq!((fvg.zones[0].bottom, fvg.zones[0].top, fvg.zones[0].bullish, fvg.zones[0].start), (11.0, 13.0, true, 7));
    // The same jump on a chart of big candles is not a gap.
    let loud: Vec<Bar> = (0..6).map(|t| bar(t, 10.0, 20.0, 5.0, 19.0)).chain(gap[6..].iter().copied()).collect();
    assert!(by_id("fvg").unwrap().run(&loud, &[5.0]).zones.is_empty());

    let bars = synthetic(800, 60, 1_700_000_000, 100.0, 11);
    let ob = by_id("orderblocks").unwrap().run(&bars, &[5.0, 8.0]);
    assert!(!ob.zones.is_empty() && ob.zones.len() <= 8);
    let bos = by_id("bos").unwrap().run(&bars, &[5.0]);
    for z in &bos.zones {
        let broke = &bars[z.end];
        assert!(if z.bullish { broke.c > z.top } else { broke.c < z.top }, "a break needs a close beyond the level");
    }
}

#[test]
fn smart_money_concept_parts_switch_on_and_off() {
    use openview::indicators::by_id;
    // A wandering series long enough for swing structure.
    let bars: Vec<openview::core::Bar> = (0..1500)
        .map(|i| {
            let m = 2600.0 + 60.0 * ((i as f64) * 0.021).sin() + 25.0 * ((i as f64) * 0.13).sin() + (i % 7) as f64;
            openview::core::Bar { t: 1_700_000_000 + i * 3600, o: m, h: m + 4.0 + (i % 5) as f64, l: m - 3.0 - (i % 3) as f64, c: m + ((i % 4) as f64 - 1.5), v: 1.0 }
        })
        .collect();
    let smc = by_id("smc").unwrap();
    let all = smc.run(&bars, &smc.defaults());
    let has = |o: &openview::indicators::Output, label: &str| o.zones.iter().any(|z| z.label == label);
    assert!(has(&all, "BOS") || has(&all, "CHoCH"), "structure");
    assert!(all.zones.iter().any(|z| z.label == "OB" && z.minor), "internal order blocks");
    assert!(all.zones.iter().any(|z| z.label == "P"), "support / resistance");
    assert!(!all.art.is_empty(), "MSB & OB");
    // Every switch off leaves nothing.
    let mut p = smc.defaults();
    for (k, (name, _)) in smc.params.iter().enumerate() {
        if name.starts_with("Show ") {
            p[k] = 2.0;
        }
    }
    let none = smc.run(&bars, &p);
    assert!(none.zones.is_empty() && none.art.is_empty());
}
