//! The kept indicators against TradingView. `tradingview.json` holds candles and what
//! TradingView's own scripts give on them: the Pine reference formulas (ta.ema, ta.rsi,
//! ta.stoch, ta.sma), the built-in RSI, Stochastic, Volume and Pivot Points Standard, the
//! Moving average crossover, Auto fib retracement with the ZigZag library (MPL-2.0),
//! MSB-OB, and LuxAlgo's Smart Money Concepts. Those scripts were run outside this
//! repository; only their output is kept here.

use openview::core::Bar;
use openview::indicators::{by_id, luxalgo_smc as smc, msb, specs, inputs};
use serde_json::Value;

fn sets() -> Vec<(String, Vec<Bar>, Value)> {
    let v: Value = serde_json::from_str(include_str!("tradingview.json")).unwrap();
    v["sets"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, s)| {
            let bars = s["bars"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    let f: Vec<f64> = r.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
                    Bar { t: f[0] as i64, o: f[1], h: f[2], l: f[3], c: f[4], v: f[5] }
                })
                .collect();
            (name.clone(), bars, s["expect"].clone())
        })
        .collect()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-8 * b.abs().max(1.0)
}

fn same_series(name: &str, got: &[f64], want: &Value) {
    let want = want.as_array().unwrap();
    assert_eq!(got.len(), want.len(), "{name}: length");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        match w.as_f64() {
            None => assert!(!g.is_finite(), "{name} bar {i}: TradingView has no value, we have {g}"),
            Some(w) => assert!(close(*g, w), "{name} bar {i}: {g} against TradingView's {w}"),
        }
    }
}

fn plot(id: &str, params: &[f64], bars: &[Bar], k: usize) -> Vec<f64> {
    by_id(id).unwrap().run(bars, params).plots[k].values.clone()
}

#[test]
fn moving_averages_oscillators_and_volume() {
    let (_, bars, e) = sets().into_iter().find(|s| s.0 == "goldlike_30m").unwrap();
    same_series("SMA 9", &plot("sma", &[9.0], &bars, 0), &e["sma9"]);
    same_series("EMA 9", &plot("ema", &[9.0], &bars, 0), &e["ema9"]);
    same_series("EMA 20", &plot("ema", &[20.0], &bars, 0), &e["ema20"]);
    same_series("RSI", &plot("rsi", &[14.0, 14.0, 1.0], &bars, 0), &e["rsi"]);
    same_series("RSI MA", &plot("rsi", &[14.0, 14.0, 1.0], &bars, 1), &e["rsi_ma"]);
    // TradingView's own defaults; the app starts on the owner's 5, 3, 3.
    let defaults = vec![14.0, 1.0, 3.0];
    same_series("Stochastic %K", &plot("stoch", &defaults, &bars, 0), &e["stoch_k"]);
    same_series("Stochastic %D", &plot("stoch", &defaults, &bars, 1), &e["stoch_d"]);
    same_series("Volume MA", &plot("volume", &[20.0], &bars, 1), &e["vol_ma"]);
}

#[test]
fn moving_average_crossover() {
    for (name, bars, e) in sets() {
        let o = by_id("sma_cross").unwrap().run(&bars, &by_id("sma_cross").unwrap().defaults());
        let crosses: Vec<usize> = openview::overlays::crosses(&o.plots[0].values, &o.plots[1].values).into_iter().map(|c| c.0).collect();
        let marked: Vec<usize> = (0..bars.len()).filter(|&i| o.plots[2].values[i].is_finite()).collect();
        assert_eq!(marked, crosses, "{name}: a cross on each");
        let want: Vec<usize> = e["crosses"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect();
        assert_eq!(crosses, want, "{name}");
    }
}

#[test]
fn auto_fib_last_leg() {
    for (name, bars, e) in sets() {
        for cut in e["fib"].as_array().unwrap() {
            let c = cut.as_array().unwrap();
            let k = c[0].as_u64().unwrap() as usize;
            let got = openview::overlays::swing_fib(&bars[..k], 3.0, 10);
            match c[1].as_u64() {
                None => assert!(got.is_none(), "{name} at {k}: {got:?}"),
                Some(start) => {
                    let (i, j, from, to) = got.unwrap_or_else(|| panic!("{name} at {k}: no leg"));
                    assert_eq!((i as u64, j as u64), (start, c[2].as_u64().unwrap()), "{name} at {k}");
                    assert!(close(from, c[3].as_f64().unwrap()) && close(to, c[4].as_f64().unwrap()), "{name} at {k}");
                }
            }
        }
    }
}

fn rows(v: &Value) -> Vec<Vec<Value>> {
    v.as_array().unwrap().iter().map(|r| r.as_array().unwrap().clone()).collect()
}

#[test]
fn smart_money_concepts() {
    for (name, bars, e) in sets() {
        for cut in e["smc"].as_array().unwrap() {
            let k = cut["cut"].as_u64().unwrap() as usize;
            let mut p = by_id("smc").unwrap().defaults();
            inputs::set(specs("smc").unwrap(), &mut p, smc::GAPS, "Fair Value Gaps", 1.0);
            let s = smc::find(&bars[..k], &smc::Settings::read(&p), &[]);
            let internal: Vec<smc::Break> = s.events.iter().filter_map(|e| if let smc::Event::Internal(x) = e { Some(*x) } else { None }).collect();
            let swing: Vec<smc::Break> = s.events.iter().filter_map(|e| if let smc::Event::Swing(x) = e { Some(*x) } else { None }).collect();
            let breaks = |got: &[smc::Break], want: &Value, what: &str| {
                let want = rows(want);
                assert_eq!(got.len(), want.len(), "{name} at {k}: {what} count");
                for (g, w) in got.iter().zip(&want) {
                    let same = g.from as u64 == w[0].as_u64().unwrap()
                        && g.to as u64 == w[1].as_u64().unwrap()
                        && close(g.level, w[2].as_f64().unwrap())
                        && g.bullish == w[3].as_bool().unwrap()
                        && g.choch == w[4].as_bool().unwrap();
                    assert!(same, "{name} at {k}: {what} {g:?} against {w:?}");
                }
            };
            breaks(&internal, &cut["internal"], "internal break");
            breaks(&swing, &cut["swing"], "swing break");
            let want = rows(&cut["blocks"]);
            let shown: Vec<_> = s.internal_blocks.iter().take(5).collect();
            assert_eq!(shown.len(), want.len(), "{name} at {k}: blocks");
            for (g, w) in shown.iter().zip(&want) {
                assert!(g.bar as u64 == w[0].as_u64().unwrap() && close(g.high, w[1].as_f64().unwrap()) && close(g.low, w[2].as_f64().unwrap()) && g.bullish == w[3].as_bool().unwrap(), "{name} at {k}: block {g:?} against {w:?}");
            }
            let want = rows(&cut["gaps"]);
            assert_eq!(s.gaps.len(), want.len(), "{name} at {k}: gaps");
            for (g, w) in s.gaps.iter().zip(&want) {
                assert!(g.bar as u64 == w[0].as_u64().unwrap() && close(g.near, w[1].as_f64().unwrap()) && close(g.far, w[2].as_f64().unwrap()) && g.bullish == w[3].as_bool().unwrap(), "{name} at {k}: gap {g:?} against {w:?}");
            }
        }
    }
}

#[test]
fn market_structure_break_and_order_blocks() {
    for (name, bars, e) in sets() {
        let m = msb::run(&bars, 9, 0.33);
        let mut got: Vec<(String, u64, f64, f64)> = m.boxes.iter().map(|b| (b.kind.to_string(), b.left as u64, b.top, b.bottom)).collect();
        got.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
        let want = rows(&e["msb_boxes"]);
        assert_eq!(got.len(), want.len(), "{name}: boxes {got:?}");
        for (g, w) in got.iter().zip(&want) {
            assert!(g.0 == w[0].as_str().unwrap() && g.1 == w[1].as_u64().unwrap() && close(g.2, w[2].as_f64().unwrap()) && close(g.3, w[3].as_f64().unwrap()), "{name}: box {g:?} against {w:?}");
        }
        let want = rows(&e["msb_breaks"]);
        assert_eq!(m.breaks.len(), want.len(), "{name}: MSB count");
        for (g, w) in m.breaks.iter().zip(&want) {
            assert!(g.bullish == w[0].as_bool().unwrap() && g.from as f64 == w[1].as_f64().unwrap() && g.to as f64 == w[2].as_f64().unwrap() && close(g.level, w[3].as_f64().unwrap()), "{name}: MSB {g:?} against {w:?}");
        }
    }
}

#[test]
fn pivot_points_standard() {
    for (name, bars, e) in sets() {
        // TradingView's own settings: Auto, every level, no rounding.
        let o = by_id("sr").unwrap().run(&bars, &[1.0, 15.0, 5.0, 2.0]);
        let want = rows(&e["pivots"]);
        assert_eq!(o.zones.len(), want.len(), "{name}: levels");
        for (z, w) in o.zones.iter().zip(&want) {
            assert!(z.start as u64 == w[0].as_u64().unwrap() && z.end as u64 == w[1].as_u64().unwrap() && close(z.top, w[2].as_f64().unwrap()) && z.label == w[3].as_str().unwrap(), "{name}: {z:?} against {w:?}");
        }
    }
}
