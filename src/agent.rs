//! Lets a local agent control the running app. `OpenView --mcp` speaks MCP on stdio
//! and passes each tool call to the app over a token-protected localhost socket.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

/// One tool call waiting for the app, and where its answer goes.
pub struct Request {
    pub tool: String,
    pub args: Value,
    pub reply: Sender<Result<String, String>>,
}

pub fn info_path() -> PathBuf {
    std::env::var_os("OPENVIEW_AGENT_FILE").map(PathBuf::from).unwrap_or_else(|| crate::state::State::path().with_file_name("agent.json"))
}

fn token() -> Option<String> {
    let mut b = [0u8; 24];
    getrandom::fill(&mut b).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _ = std::fs::remove_file(path);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(path)?.write_all(text.as_bytes())
}

/// Listen on this computer only. `wake` asks the app to look at its queue.
pub fn serve(path: PathBuf, wake: impl Fn() + Send + Clone + 'static) -> std::io::Result<Receiver<Request>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let token = token().ok_or_else(|| std::io::Error::other("no random numbers"))?;
    write_private(&path, &json!({"port": listener.local_addr()?.port(), "token": token}).to_string())?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (tx, token, wake) = (tx.clone(), token.clone(), wake.clone());
            std::thread::spawn(move || {
                let _ = answer(stream, &token, &tx, wake);
            });
        }
    });
    Ok(rx)
}

fn answer(stream: TcpStream, token: &str, tx: &Sender<Request>, wake: impl Fn()) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut line = String::new();
    BufReader::new((&stream).take(1 << 20)).read_line(&mut line)?;
    let v: Value = serde_json::from_str(&line).unwrap_or_default();
    let result = if v["token"].as_str() != Some(token) {
        Err(crate::errors::AGENT_REQUEST.text("wrong token"))
    } else {
        let (reply, back) = mpsc::channel();
        let sent = tx.send(Request { tool: v["tool"].as_str().unwrap_or("").to_string(), args: v["args"].clone(), reply });
        wake();
        match sent {
            Ok(()) => back.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| Err(crate::errors::APP_CLOSED.text("it did not answer"))),
            Err(_) => Err(crate::errors::APP_CLOSED.text("it is closing")),
        }
    };
    let out = match result {
        Ok(text) => json!({"ok": true, "text": text}),
        Err(text) => json!({"ok": false, "text": text}),
    };
    writeln!(&stream, "{out}")
}

/// Send one tool call to the running app.
pub fn call(path: &Path, tool: &str, args: &Value) -> Result<String, String> {
    let closed = crate::errors::APP_CLOSED.text("");
    let closed = closed.as_str();
    let info: Value = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or(closed)?;
    let port = info["port"].as_u64().and_then(|p| u16::try_from(p).ok()).ok_or(closed)?;
    let mut s = TcpStream::connect(("127.0.0.1", port)).map_err(|_| closed)?;
    s.set_read_timeout(Some(Duration::from_secs(25))).map_err(|e| e.to_string())?;
    writeln!(s, "{}", json!({"token": info["token"], "tool": tool, "args": args})).map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&line).map_err(|_| closed)?;
    let text = v["text"].as_str().unwrap_or("").to_string();
    if v["ok"] == true {
        Ok(text)
    } else {
        Err(text)
    }
}

fn tool(name: &str, description: &str, props: Value, required: &[&str]) -> Value {
    json!({"name": name, "description": description, "inputSchema": {"type": "object", "properties": props, "required": required}})
}

pub fn tools() -> Value {
    let s = |d: &str| json!({"type": "string", "description": d});
    let n = |d: &str| json!({"type": "number", "description": d});
    let b = |d: &str| json!({"type": "boolean", "description": d});
    json!([
        tool("get_chart", "Exactly what is on the chart now: symbol, price, candles, indicator values, zones, structure, levels, drawings, signals, alerts. Times are UTC.",
            json!({"candles": n("How many recent candles to include (default 40, max 1000)"), "pane": n("Chart number from 0; default is the active one")}), &[]),
        tool("set_chart", "Change what is shown. Give only what should change.",
            json!({"pane": n("Chart number from 0"), "symbol": s("e.g. BTCUSDT or XAUUSD"), "source": s("binance or mt5"), "timeframe": s("1m 3m 5m 15m 30m 1H 2H 4H 6H 12H 1D 1W 1M"),
                "type": s("Candles, Hollow candles, Heikin Ashi, Bars, Line, Step line, Area, Baseline"), "layout": n("1, 2 or 4 charts"), "log": b("log scale"), "percent": b("percent scale"),
                "bars": n("How many candles fit on screen"), "compare": s("Symbol to compare on the same source, empty to remove")}), &[]),
        tool("indicators", "List, add, change or remove indicators on a chart.",
            json!({"action": s("list, catalog, add, set, remove or clear"), "query": s("catalog search text"), "id": s("indicator id to add"), "index": n("position in the list, for set and remove"), "params": {"type": "array", "items": {"type": "number"}}, "pane": n("Chart number")}), &["action"]),
        tool("create_indicator", "Make your own indicator from formulas and add it to the chart. Series: open high low close volume hl2 hlc3; + - * / > < >= <=; sma ema rma wma stdev sum highest lowest shift change rsi (x,n); abs sqrt log min max.",
            json!({"name": s("Unique name"), "overlay": b("true: on the price chart"), "lines": {"type": "array", "items": {"type": "object", "properties": {"name": {"type": "string"}, "formula": {"type": "string"}}, "required": ["name", "formula"]}}, "pine": s("A TradingView Pine Script (version 4 to 6) to run instead of lines"), "delete": b("delete the named custom indicator instead")}), &["name"]),
        tool("draw", "Add, list or remove drawings. A point is [time, price]; time is unix seconds or candles back from the newest (0, -10, ...). Highlight colours the full chart width between two prices.",
            json!({"action": s("add, list, remove or clear"), "tool": s("Trend line, Ray, Extended line, Arrow, Horizontal line, Horizontal ray, Vertical line, Cross line, Parallel channel, Pitchfork, Fibonacci retracement, Fibonacci extension, Fibonacci fan, Fibonacci time zones, Rectangle, Highlight, Ellipse, Triangle, Text, Price label, Measure"), "points": {"type": "array", "items": {"type": "array", "items": {"type": "number"}}}, "text": s("for Text"), "color": {"type": ["string", "array"], "items": {"type": "integer"}, "description": "for add: green, red, orange, blue, gray, [r,g,b] or [r,g,b,a], each 0 to 255"}, "index": n("for remove")}), &["action"]),
        tool("alerts", "Price alerts on the active symbol.", json!({"action": s("add, list or remove"), "price": n("level"), "index": n("for remove")}), &["action"]),
        tool("settings", "Read or change every setting: dark, motion, show_watch, watch, signals, smc (zones and structure), look (colours as [r,g,b] by slot), looks (saved), levels. Call with no patch to read them.",
            json!({"patch": {"type": "object", "description": "Only the keys to change; nested objects merge, null removes a key"}}), &[]),
        tool("my_setup", "Apply the user's daily setup to the active chart.", json!({}), &[]),
        tool("replay", "Practice on past candles.", json!({"action": s("start, step, play, pause or exit"), "bars_back": n("for start"), "steps": n("for step")}), &["action"]),
        tool("account", "MetaTrader 5 account, open positions and recent deals.", json!({}), &[]),
        tool("trade", "Market order in MetaTrader 5, or close or change a position. Off unless the person allowed agent trading.",
            json!({"action": s("buy, sell, close or modify"), "symbol": s("MetaTrader symbol; default is the active chart"), "volume": n("lots"), "ticket": n("position, for close and modify"), "sl": n("stop loss price, 0 removes"), "tp": n("take profit price, 0 removes")}), &["action"]),
        tool("undo", "Undo the last change made by the agent.", json!({}), &[]),
    ])
}

/// Answer one MCP message; `None` for notifications.
pub fn handle(msg: &Value, call: impl Fn(&str, &Value) -> Result<String, String>) -> Option<Value> {
    let id = msg.get("id")?.clone();
    let result = match msg["method"].as_str().unwrap_or("") {
        "initialize" => json!({
            "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "openview", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "Controls the OpenView chart window the user has open. Trading works only if the person allowed it, and orders may wait for their confirmation on screen.",
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let name = msg["params"]["name"].as_str().unwrap_or("");
            let args = msg["params"].get("arguments").cloned().unwrap_or_else(|| json!({}));
            let (text, error) = match call(name, &args) {
                Ok(t) => (t, false),
                Err(t) => (t, true),
            };
            json!({"content": [{"type": "text", "text": text}], "isError": error})
        }
        _ => return Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}})),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// The `--mcp` process: MCP on stdin and stdout until the agent closes it.
pub fn stdio() {
    let path = info_path();
    let mut out = std::io::stdout();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(reply) = handle(&msg, |t, a| call(&path, t, a)) {
            if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_mcp() {
        let echo = |t: &str, _: &Value| Ok(t.to_string());
        let init = handle(&json!({"id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}}), echo).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert!(handle(&json!({"method": "notifications/initialized"}), echo).is_none());
        let list = handle(&json!({"id": 2, "method": "tools/list"}), echo).unwrap();
        assert!(list["result"]["tools"].as_array().unwrap().len() >= 10);
        let r = handle(&json!({"id": 3, "method": "tools/call", "params": {"name": "undo"}}), echo).unwrap();
        assert_eq!(r["result"]["content"][0]["text"], "undo");
    }

    #[test]
    fn only_the_right_token_gets_in() {
        let path = std::env::temp_dir().join(format!("openview-agent-{}.json", std::process::id()));
        let rx = serve(path.clone(), || {}).unwrap();
        std::thread::spawn(move || {
            for r in rx {
                let _ = r.reply.send(Ok(format!("did {}", r.tool)));
            }
        });
        assert_eq!(call(&path, "undo", &json!({})).unwrap(), "did undo");
        let mut info: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        info["token"] = json!("guess");
        std::fs::write(&path, info.to_string()).unwrap();
        assert_eq!(call(&path, "undo", &json!({})), Err(crate::errors::AGENT_REQUEST.text("wrong token")));
        let _ = std::fs::remove_file(path);
    }
}
