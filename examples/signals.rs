//! `cargo run --release --example signals -- bars.csv` prints the app's own buy and sell
//! signals (default settings) as `index,buy,stop` rows, then the trailing line, then the
//! score the chart's panel shows. CSV rows: time,open,high,low,close,volume.
//! Used by tests/backtest.py.
use openview::core::Bar;
use openview::signals::{run, Settings};

fn main() {
    let path = std::env::args().nth(1).expect("usage: signals bars.csv");
    let bars: Vec<Bar> = std::fs::read_to_string(path)
        .expect("read csv")
        .lines()
        .map(|l| {
            let f: Vec<f64> = l.split(',').map(|x| x.parse().expect("number")).collect();
            Bar { t: f[0] as i64, o: f[1], h: f[2], l: f[3], c: f[4], v: f[5] }
        })
        .collect();
    let r = run(&bars, &Settings::default());
    for s in &r.signals {
        println!("S,{},{},{}", s.index, u8::from(s.buy), s.stop);
    }
    for (i, t) in r.trail.iter().enumerate().filter(|(_, t)| t.is_finite()) {
        println!("T,{i},{t}");
    }
    let q = r.score;
    println!("Q,{},{},{},{},{}", q.done, q.hit[0], q.hit[1], q.hit[2], q.stopped);
}
