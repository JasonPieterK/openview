"""Replay videos of closed trades, for OpenView. One command as JSON on stdin, answers as
JSON lines on stdout. Reads the terminal's history and candles; sends nothing to a broker.

  {"cmd": "list", "days": 30}
  {"cmd": "make", "days": 30, "ids": [1, 2], "out": DIR, "options": {...}}
"""
import json
import os
import sys
from datetime import datetime, timedelta, timezone

HERE = os.path.dirname(os.path.abspath(__file__))


def say(**line):
    print(json.dumps(line), flush=True)


def when(seconds):
    """The broker's clock, as the terminal gives it."""
    return datetime.fromtimestamp(seconds, timezone.utc).replace(tzinfo=None)


def closed(mt5, days):
    """Closed positions, newest first, each with its entry, exit and what it made."""
    now = datetime.now(timezone.utc)
    deals = mt5.history_deals_get(now - timedelta(days=days), now + timedelta(days=2))
    by = {}
    for d in deals or []:
        if d.type in (0, 1) and d.position_id:
            by.setdefault(d.position_id, []).append(d)
    out = []
    for ident, group in by.items():
        ins = [d for d in group if d.entry == 0]
        outs = [d for d in group if d.entry != 0]
        vol_in, vol_out = sum(d.volume for d in ins), sum(d.volume for d in outs)
        # Still open, or opened before the period asked for: not a whole trade.
        if not ins or not outs or vol_out < vol_in - 1e-9:
            continue
        sl = tp = 0.0
        orders = getattr(mt5, "history_orders_get", lambda **_: None)(position=ident)
        for o in orders or []:
            sl, tp = o.sl or sl, o.tp or tp
        price = lambda ds: sum(d.price * d.volume for d in ds) / sum(d.volume for d in ds)
        out.append(dict(id=ident, symbol=ins[0].symbol, side="buy" if ins[0].type == 0 else "sell", lots=round(vol_in, 2),
                        entry_time=min(d.time for d in ins), entry=price(ins), exit_time=max(d.time for d in outs), exit=price(outs),
                        sl=sl or None, tp=tp or None, profit=sum(d.profit for d in group),
                        commission=sum(d.commission for d in group), swap=sum(d.swap for d in group)))
    out.sort(key=lambda t: -t["exit_time"])
    return out


def candles(mt5, trades, tf, before, after):
    """One minute candles (coarser for long trades) around the trades."""
    first = min(t["entry_time"] for t in trades)
    last = max(t["exit_time"] for t in trades)
    minutes = {"M1": 1, "M5": 5, "M15": 15, "M30": 30, "H1": 60, "H4": 240}.get(tf or "", 0)
    held = max(1, (last - first) // 60)
    step = 1 if held <= 1500 else 5 if held <= 7500 else 15
    if minutes:
        step = min(step, minutes) if minutes <= 15 else 15
    shown = minutes or max(step, held // 60)
    # Enough on both sides for what is asked, and for the averages to settle.
    start = first - (before + 250) * shown * 60
    end = last + (after + 5) * shown * 60
    rates = mt5.copy_rates_range(trades[0]["symbol"], getattr(mt5, "TIMEFRAME_M%d" % step),
                                 datetime.fromtimestamp(start, timezone.utc), datetime.fromtimestamp(end, timezone.utc))
    if rates is None or len(rates) < 10:
        raise ValueError("MetaTrader has no candles for %s at that time." % trades[0]["symbol"])
    return [(when(int(r["time"])), float(r["open"]), float(r["high"]), float(r["low"]), float(r["close"])) for r in rates]


def make(mt5, ask):
    sys.path.insert(0, os.path.join(HERE, "replay"))
    import recap

    try:
        import imageio_ffmpeg

        os.environ["FFMPEG"] = imageio_ffmpeg.get_ffmpeg_exe()
    except ImportError:  # a developer's own ffmpeg
        pass

    o = ask.get("options") or {}
    chosen = [t for t in closed(mt5, ask.get("days", 30)) if t["id"] in set(ask["ids"])]
    if not chosen:
        raise ValueError("Those trades are no longer in the history.")
    chosen.sort(key=lambda t: t["entry_time"])
    together = bool(o.get("combine")) and len(chosen) > 1
    if together:
        if len({t["symbol"] for t in chosen}) > 1:
            raise ValueError("One video holds one symbol. Pick trades of one symbol, or make one video each.")
        if any(b["entry_time"] < a["exit_time"] - 2 for a, b in zip(chosen, chosen[1:])):
            raise ValueError("These trades overlap. Make one video each.")
    groups = [chosen] if together else [[t] for t in chosen]
    plex = os.path.join(HERE, "replay", "IBMPlexSans-%s.ttf")
    recap.OPT.clear()
    recap.OPT.update(o, fallback=plex % "Regular", fallback_bold=plex % "SemiBold", progress=True)
    recap.get_fonts()
    before, after = int(o.get("before") or 20), int(o.get("after") or 0)
    info = mt5.account_info()
    recap.OPT["balance"] = info.balance if info else 0
    made = []
    for n, group in enumerate(groups):
        say(status="Making video %d of %d" % (n + 1, len(groups)))
        symbol = mt5.symbol_info(group[0]["symbol"])
        digits = getattr(symbol, "digits", 2)
        point = getattr(symbol, "point", 10.0 ** -digits)
        # A pip: ten points where prices carry a third or fifth decimal, and for gold.
        recap.OPT["pip"] = point * 10 if digits in (3, 5) or group[0]["symbol"].upper().startswith(("XAU", "GOLD")) else point
        bars = candles(mt5, group, o.get("tf"), before, after)
        trades = [dict(t, entry_time=when(t["entry_time"]), exit_time=when(t["exit_time"])) for t in group]
        for t in trades:
            for k in ("sl", "tp"):
                if t[k] is None:
                    del t[k]
        T = recap.build(trades, bars, 0, o.get("tf") or None, "trades", o.get("scale") or None, lead=before)
        T.update(note=o.get("note"), tz="Broker", theme=o.get("theme", "dark"))
        made.append(recap.render(T, o.get("style", "terminal"), ask["out"], o.get("length") or None))
    return made


def main():
    try:
        ask = json.loads(sys.stdin.readline())
        import MetaTrader5 as mt5

        if not mt5.initialize():
            raise ValueError("MetaTrader 5 did not answer. Open it, log in, and try again.")
        try:
            if ask.get("cmd") == "list":
                say(trades=closed(mt5, ask.get("days", 30)))
            else:
                say(done=make(mt5, ask))
        finally:
            mt5.shutdown()
    except (Exception, SystemExit) as e:
        say(error=str(e) or type(e).__name__)


if __name__ == "__main__":
    main()
