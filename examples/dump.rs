//! `cargo run --release --example dump -- bars.csv` prints every indicator as JSON.
//! CSV rows: time,open,high,low,close,volume. Used by tests/compare.py.
use openview::core::Bar;
use openview::indicators::ALL;

fn main() {
    let path = std::env::args().nth(1).expect("usage: dump bars.csv");
    let bars: Vec<Bar> = std::fs::read_to_string(path)
        .expect("read csv")
        .lines()
        .map(|l| {
            let f: Vec<f64> = l.split(',').map(|x| x.parse().expect("number")).collect();
            Bar { t: f[0] as i64, o: f[1], h: f[2], l: f[3], c: f[4], v: f[5] }
        })
        .collect();
    let mut out = serde_json::Map::new();
    for ind in ALL {
        // Zone studies keep only the newest few on screen; ask for all of them.
        let mut params = ind.defaults();
        for (value, (name, _)) in params.iter_mut().zip(ind.params) {
            if *name == "Show" {
                *value = 5000.0;
            }
        }
        let o = ind.run(&bars, &params);
        let plots: Vec<_> = o.plots.iter().map(|p| serde_json::json!({"name": p.name, "v": p.values})).collect();
        out.insert(ind.id.into(), serde_json::json!({"plots": plots, "zones": o.zones.iter().map(|z| serde_json::json!([z.start, z.end, z.top, z.bottom, z.bullish, z.label])).collect::<Vec<_>>()}));
    }
    println!("{}", serde_json::Value::Object(out));
}
