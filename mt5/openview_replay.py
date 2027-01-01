"""Replay videos of closed trades, for OpenView. One command as JSON on stdin, answers as
JSON lines on stdout. Reads the terminal's history and candles; sends nothing to a broker.

  {"cmd": "list", "days": 30}
  {"cmd": "make", "days": 30, "ids": [1, 2], "out": DIR, "options": {...}}
  {"cmd": "preview", ...}   the same, for the first trade: a picture of each style, then
                            a few dozen small frames of the chosen one
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime, timedelta, timezone

HERE = os.path.dirname(os.path.abspath(__file__))


def say(**line):
    print(json.dumps(line), flush=True)


def when(seconds):
    """The broker's clock, as the terminal gives it."""
    return datetime.fromtimestamp(seconds, timezone.utc).replace(tzinfo=None)


def closed(mt5, days, only=None):
    """Closed positions, newest first, each with its entry, exit and what it made."""
    now = datetime.now(timezone.utc)
    deals = mt5.history_deals_get(now - timedelta(days=days), now + timedelta(days=2))
    by = {}
    for d in deals or []:
        if d.type in (0, 1) and d.position_id:
            by.setdefault(d.position_id, []).append(d)
    out = []
    for ident, group in by.items():
        if only is not None and ident not in only:      # the order query below is one call each
            continue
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


def setup(mt5, ask):
    """The renderer with the options in it, and the chosen trades."""
    sys.path.insert(0, os.path.join(HERE, "replay"))
    import recap

    try:
        import imageio_ffmpeg

        os.environ["FFMPEG"] = imageio_ffmpeg.get_ffmpeg_exe()
    except ImportError:  # a developer's own ffmpeg
        pass

    o = ask.get("options") or {}
    chosen = closed(mt5, ask.get("days", 30), set(ask["ids"]))
    if not chosen:
        raise ValueError("Those trades are no longer in the history.")
    chosen.sort(key=lambda t: t["entry_time"])
    plex = os.path.join(HERE, "replay", "IBMPlexSans-%s.ttf")
    recap.OPT.clear()
    recap.OPT.update(o, fallback=plex % "Regular", fallback_bold=plex % "SemiBold", progress=True)
    recap.get_fonts()
    info = mt5.account_info()
    recap.OPT["balance"] = info.balance if info else 0
    return recap, o, chosen


def story(mt5, recap, o, trade):
    """One trade, ready to be drawn."""
    before, after = int(o.get("before") or 20), int(o.get("after") or 0)
    symbol = mt5.symbol_info(trade["symbol"])
    digits = getattr(symbol, "digits", 2)
    point = getattr(symbol, "point", 10.0 ** -digits)
    # A pip: ten points where prices carry a third or fifth decimal, and for gold.
    recap.OPT["pip"] = point * 10 if digits in (3, 5) or trade["symbol"].upper().startswith(("XAU", "GOLD")) else point
    bars = candles(mt5, [trade], o.get("tf"), before, after)
    t = dict(trade, entry_time=when(trade["entry_time"]), exit_time=when(trade["exit_time"]))
    for k in ("sl", "tp"):
        if t[k] is None:
            del t[k]
    T = recap.build([t], bars, 0, o.get("tf") or None, "trades", o.get("scale") or None, lead=before)
    T.update(note=o.get("note"), tz="Broker", theme=o.get("theme", "dark"))
    return T


def make(mt5, ask):
    recap, o, chosen = setup(mt5, ask)
    style, total = o.get("style", "terminal"), len(chosen)
    together = bool(o.get("combine")) and total > 1
    out, made = ask["out"], []
    # Rendered aside and moved over, so that a stopped video leaves no half file behind.
    with tempfile.TemporaryDirectory() as work, recap.Pool() as pool:
        for n, trade in enumerate(chosen):
            say(status="Making video %d of %d" % (n + 1, total) if total > 1 else "Making the video")
            recap.OPT_PROGRESS = lambda x, n=n: say(progress=(n + 0.95 * x) / total)
            # A folder each: two trades of one minute would share a file name.
            made.append(recap.render(story(mt5, recap, o, trade), style, os.path.join(work, str(n)), o.get("length") or None, pool))
            say(progress=(n + 1) / total)
        if together:
            say(status="Joining %d trades into one video" % total)
            names = os.path.join(work, "list.txt")
            with open(names, "w", encoding="utf-8") as f:
                f.writelines("file '%s'\n" % p.replace("\\", "/").replace("'", "'\\''") for p in made)
            joined = os.path.join(work, "%d_trades_%s_%s.mp4" % (total, when(chosen[0]["entry_time"]).strftime("%Y%m%d_%H%M"), style))
            hidden = {"creationflags": 0x08000000} if os.name == "nt" else {}
            subprocess.run([os.environ.get("FFMPEG") or "ffmpeg", "-y", "-v", "error", "-f", "concat", "-safe", "0", "-i", names,
                            "-c", "copy", "-movflags", "+faststart", joined], check=True, **hidden)
            made = [joined]
        os.makedirs(out, exist_ok=True)
        kept = []
        for path in made:
            to = os.path.join(out, os.path.basename(path))
            if to in kept:
                to = "%s_%d.mp4" % (to[:-4], len(kept) + 1)
            if os.path.exists(to):
                os.remove(to)
            shutil.move(path, to)
            kept.append(to)
    return kept


def preview(mt5, ask, frames=36):
    recap, o, chosen = setup(mt5, ask)
    T = story(mt5, recap, o, chosen[0])
    out, wide = ask["out"], bool(o.get("wide"))
    size = (480, 270) if wide else (270, 480)
    chosen_style = o.get("style", "terminal")

    def picture(style, ss, s, name):
        im = recap.STYLES[style](recap.view(T, s["k"], s["nd"]), s)
        path = os.path.join(out, name)
        recap.finish(im).resize(size, recap.Image.LANCZOS).save(path + ".part", "PNG", compress_level=1)
        os.replace(path + ".part", path)
        return path

    def timeline(style):
        ss = recap.frames(T, o.get("length") or None)
        for s in ss:
            s["n"] = len(ss) - 1
        if style == "terminal":
            recap.mt5_ticks(T, ss)
        return ss

    ss = timeline(chosen_style)
    step = max(1, len(ss) // frames)
    picks = ss[::step][: frames - 1] + [ss[-1]]
    for n, s in enumerate(picks):
        say(frame=picture(chosen_style, ss, s, "frame%02d.png" % n))
        # The other styles' pictures, once there is something to look at.
        if n == 0:
            for style in recap.STYLES:
                other = timeline(style)
                say(thumb=[style, picture(style, other, other[-1], "thumb_%s.png" % style)])
    return []


def main():
    try:
        ask = json.loads(sys.stdin.readline())
        import MetaTrader5 as mt5

        if not mt5.initialize():
            raise ValueError("MetaTrader 5 did not answer. Open it, log in, and try again.")
        try:
            if ask.get("cmd") == "list":
                say(trades=closed(mt5, ask.get("days", 30)))
            elif ask.get("cmd") == "preview":
                say(done=preview(mt5, ask))
            else:
                say(done=make(mt5, ask))
        finally:
            mt5.shutdown()
    except (Exception, SystemExit) as e:
        say(error=str(e) or type(e).__name__)


if __name__ == "__main__":
    main()
