"""OpenView's link to MetaTrader 5: JSON lines on stdin (requests) and stdout (events).

Uses the official MetaTrader5 package, which attaches to the terminal on this computer
and its saved login. OpenView starts this program; it ends when OpenView closes.
"""

import json
import queue
import subprocess
import sys
import threading
import time
from datetime import datetime, timedelta, timezone

import MetaTrader5 as mt5

MAGIC = 560142
BARS = 1000
FRAMES = {
    60: "M1", 180: "M3", 300: "M5", 900: "M15", 1800: "M30", 3600: "H1", 7200: "H2",
    14400: "H4", 21600: "H6", 43200: "H12", 86400: "D1", 604800: "W1", 2592000: "MN1",
}
REASONS = {
    10004: "The price moved (requote). Try again.",
    10006: "The broker rejected the order.",
    10012: "The broker did not answer in time. Check MetaTrader 5 before trying again.",
    10013: "The broker does not accept this request.",
    10014: "That volume is not allowed for this symbol.",
    10015: "The price is no longer valid. Try again.",
    10016: "Stop loss or take profit is on the wrong side or too close.",
    10017: "Trading is disabled for this account.",
    10018: "The market is closed.",
    10019: "Not enough free margin.",
    10020: "The price moved. Try again.",
    10021: "No price right now.",
    10024: "Too many requests at once. Wait a moment and try again.",
    10026: "The broker does not allow automated orders on this account.",
    10027: "Turn on Algo Trading in MetaTrader 5.",
    10028: "The broker is still working on this trade. Try again.",
    10029: "Too close to the market price: the broker has frozen this trade.",
    10031: "No connection to the broker.",
    10033: "Too many pending orders.",
    10034: "The volume limit for this symbol is reached.",
    10038: "The volume to close is larger than the position.",
    10039: "A close order for this position is already on its way.",
    10040: "Too many open positions.",
    10042: "Only buying is allowed for this symbol.",
    10043: "Only selling is allowed for this symbol.",
    10044: "Only closing is allowed for this symbol.",
    10045: "The broker closes the oldest position first (FIFO).",
    10046: "This account cannot hold buys and sells of one symbol at once.",
}
DONE = (10008, 10009, 10010)
# Not failures: what was asked for is already so. OpenView counts these texts apart.
UNCHANGED, GONE = "already set", "already closed"
ALREADY = {10025: UNCHANGED, 10036: GONE}
ORDERS = ("order", "close", "modify", "pending", "cancel", "move")


def emit(ev, **fields):
    fields["ev"] = ev
    sys.stdout.write(json.dumps(fields, separators=(",", ":")) + "\n")
    sys.stdout.flush()


def terminal_running():
    """True when a terminal process exists, so a retry never reopens one the person closed."""
    if sys.platform != "win32":
        return True
    out = subprocess.run(
        ["tasklist", "/FI", "IMAGENAME eq terminal64.exe", "/NH"],
        capture_output=True, text=True, creationflags=0x08000000,
    ).stdout
    return "terminal64.exe" in out


def symbol_list():
    out = []
    for s in mt5.symbols_get() or []:
        # Only what can actually be quoted and traded.
        if s.trade_mode == 0:
            continue
        out.append({
            "name": s.name, "path": s.path, "desc": s.description, "digits": s.digits,
            "min": s.volume_min, "max": s.volume_max, "step": s.volume_step,
        })
    return out


def bar(r):
    return [int(r["time"]), float(r["open"]), float(r["high"]), float(r["low"]), float(r["close"]), float(r["tick_volume"])]


def rates(symbol, seconds, count):
    frame = getattr(mt5, "TIMEFRAME_" + FRAMES.get(seconds, "M15"))
    got = mt5.copy_rates_from_pos(symbol, frame, 0, count)
    out = [] if got is None else [bar(r) for r in got]
    # Some brokers send no monthly history; the months can be built from days.
    if not out and seconds == 2592000:
        days = mt5.copy_rates_from_pos(symbol, mt5.TIMEFRAME_D1, 0, min(count * 31, 20000))
        out = months([] if days is None else [bar(r) for r in days])[-count:]
    return out


def months(days):
    """Daily candles joined into monthly ones."""
    out, last = [], None
    for t, o, h, l, c, v in days:
        d = datetime.fromtimestamp(t, timezone.utc)
        if (d.year, d.month) != last:
            last = (d.year, d.month)
            out.append([int(datetime(d.year, d.month, 1, tzinfo=timezone.utc).timestamp()), o, h, l, c, v])
        else:
            m = out[-1]
            m[2], m[3], m[4], m[5] = max(m[2], h), min(m[3], l), c, m[5] + v
    return out


def account():
    a, t = mt5.account_info(), mt5.terminal_info()
    if a is None or t is None:
        return None
    return {
        "login": a.login, "server": a.server, "currency": a.currency, "leverage": a.leverage,
        "balance": a.balance, "equity": a.equity, "margin": a.margin, "free": a.margin_free, "profit": a.profit,
        "demo": a.trade_mode == 0,
        "trade_allowed": bool(t.trade_allowed and a.trade_allowed and not t.tradeapi_disabled),
        "ping": round(getattr(t, "ping_last", 0) / 1000.0),
    }


def today(now):
    """Closed result since the broker's midnight; `now` is the newest tick time."""
    start = now - now % 86400
    got = mt5.history_deals_get(datetime.fromtimestamp(start, timezone.utc), datetime.fromtimestamp(start + 2 * 86400, timezone.utc)) or []
    return sum(d.profit + d.commission + d.swap for d in got if d.type in (0, 1) and d.time >= start)


def per_unit(symbol, ask):
    """Account money lost per lot when the price moves 1.0 against a buy."""
    move = ask * 0.01
    got = mt5.order_calc_profit(mt5.ORDER_TYPE_BUY, symbol, 1.0, ask, ask - move)
    return -got / move if got is not None and got < 0 else 0.0


def positions():
    return [{
        "ticket": p.ticket, "symbol": p.symbol, "buy": p.type == 0, "volume": p.volume,
        "open": p.price_open, "now": p.price_current, "sl": p.sl, "tp": p.tp,
        "profit": p.profit, "swap": p.swap, "time": int(p.time),
    } for p in (mt5.positions_get() or [])]


def resting():
    """Limit and stop orders still waiting for their price."""
    kinds = {
        mt5.ORDER_TYPE_BUY_LIMIT: (True, False), mt5.ORDER_TYPE_SELL_LIMIT: (False, False),
        mt5.ORDER_TYPE_BUY_STOP: (True, True), mt5.ORDER_TYPE_SELL_STOP: (False, True),
    }
    return [{
        "ticket": o.ticket, "symbol": o.symbol, "buy": kinds[o.type][0], "stop": kinds[o.type][1],
        "volume": o.volume_current, "price": o.price_open, "sl": o.sl, "tp": o.tp, "magic": o.magic,
    } for o in (mt5.orders_get() or []) if o.type in kinds]


def deals(days):
    end = datetime.now(timezone.utc) + timedelta(days=2)
    got = mt5.history_deals_get(end - timedelta(days=days + 2), end) or []
    return [{
        "ticket": d.ticket, "position": d.position_id, "symbol": d.symbol, "buy": d.type == 0,
        "entry": d.entry == 0, "volume": d.volume, "price": d.price,
        "profit": d.profit, "commission": d.commission, "swap": d.swap, "time": int(d.time),
        "reason": int(getattr(d, "reason", 0)),
    } for d in got if d.type in (0, 1)][-500:]


def fillings(info):
    """The filling modes this symbol accepts, best first."""
    flags = info.filling_mode
    out = []
    if flags & 1:
        out.append(mt5.ORDER_FILLING_FOK)
    if flags & 2:
        out.append(mt5.ORDER_FILLING_IOC)
    out.append(mt5.ORDER_FILLING_RETURN)
    return out


def send(request, info):
    """Send once per filling mode until the broker accepts the mode. Never resends an accepted order."""
    result = None
    for filling in fillings(info):
        result = mt5.order_send(dict(request, type_filling=filling))
        if result is None or result.retcode != 10030:  # 10030: unsupported filling mode
            break
    return answer(result)


def market(symbol, buy, volume, position=None, sl=0.0, tp=0.0):
    info = mt5.symbol_info(symbol)
    tick = mt5.symbol_info_tick(symbol)
    if info is None or tick is None:
        return False, "No price for %s." % symbol
    request = {
        "action": mt5.TRADE_ACTION_DEAL, "symbol": symbol, "volume": float(volume),
        "type": mt5.ORDER_TYPE_BUY if buy else mt5.ORDER_TYPE_SELL,
        "price": tick.ask if buy else tick.bid, "deviation": 20, "magic": MAGIC,
        "comment": "OpenView", "type_time": mt5.ORDER_TIME_GTC,
    }
    if position is not None:
        request["position"] = int(position)
    if sl:
        request["sl"] = round(float(sl), info.digits)
    if tp:
        request["tp"] = round(float(tp), info.digits)
    return send(request, info)


def pending(q):
    symbol, buy, stop = q["symbol"], q["side"] == "buy", bool(q.get("stop"))
    mt5.symbol_select(symbol, True)
    info = mt5.symbol_info(symbol)
    if info is None:
        return False, "No price for %s." % symbol
    return answer(mt5.order_send(pending_request(info, symbol, buy, stop, q["volume"], q["price"], q.get("sl"), q.get("tp"))))


def pending_request(info, symbol, buy, stop, volume, price, sl, tp):
    if buy:
        kind = mt5.ORDER_TYPE_BUY_STOP if stop else mt5.ORDER_TYPE_BUY_LIMIT
    else:
        kind = mt5.ORDER_TYPE_SELL_STOP if stop else mt5.ORDER_TYPE_SELL_LIMIT
    request = {
        "action": mt5.TRADE_ACTION_PENDING, "symbol": symbol, "volume": float(volume), "type": kind,
        "price": round(float(price), info.digits), "magic": MAGIC, "comment": "OpenView",
        "type_time": mt5.ORDER_TIME_GTC, "type_filling": mt5.ORDER_FILLING_RETURN,
    }
    for key, level in (("sl", sl), ("tp", tp)):
        if level:
            request[key] = round(float(level), info.digits)
    return request


def move(q):
    """Another price for a waiting order. A limit cannot become a stop order at the broker, so
    then the new one is checked first, the old one removed and only after that the new one
    placed: there are never two."""
    got = mt5.orders_get(ticket=int(q["ticket"]))
    if not got:
        return True, GONE
    o = got[0]
    buy, stop = o.type in (mt5.ORDER_TYPE_BUY_LIMIT, mt5.ORDER_TYPE_BUY_STOP), bool(q["stop"])
    info = mt5.symbol_info(o.symbol)
    if info is None:
        return False, "No price for %s." % o.symbol
    price = round(float(q["price"]), info.digits)
    if stop == (o.type in (mt5.ORDER_TYPE_BUY_STOP, mt5.ORDER_TYPE_SELL_STOP)):
        request = {"action": mt5.TRADE_ACTION_MODIFY, "order": o.ticket, "symbol": o.symbol, "price": price, "sl": o.sl, "tp": o.tp,
                   "type_time": getattr(o, "type_time", mt5.ORDER_TIME_GTC)}
        if getattr(o, "time_expiration", 0):
            request["expiration"] = o.time_expiration
        return answer(mt5.order_send(request))
    request = pending_request(info, o.symbol, buy, stop, o.volume_current, price, o.sl, o.tp)
    checked = mt5.order_check(request)
    if checked is None or checked.retcode not in (0,) + DONE:
        return answer(checked)
    ok, why = answer(mt5.order_send({"action": mt5.TRADE_ACTION_REMOVE, "order": o.ticket}))
    if not ok or why == GONE:
        return ok, why
    ok, why = answer(mt5.order_send(request))
    return ok, why if ok else "The old order was removed, but the new one was not placed. " + why


def answer(result):
    if result is None:
        return False, "MetaTrader did not answer: %s" % (mt5.last_error(),)
    if result.retcode in DONE:
        return True, ""
    if result.retcode in ALREADY:
        return True, ALREADY[result.retcode]
    return False, REASONS.get(result.retcode, "%s (code %s)" % (result.comment, result.retcode))


def one_position(ticket):
    got = mt5.positions_get(ticket=int(ticket))
    return got[0] if got else None


def trade(q):
    cmd = q["cmd"]
    if cmd == "order":
        mt5.symbol_select(q["symbol"], True)
        return market(q["symbol"], q["side"] == "buy", q["volume"], sl=q.get("sl", 0), tp=q.get("tp", 0))
    if cmd == "pending":
        return pending(q)
    if cmd == "move":
        return move(q)
    if cmd == "cancel":
        if not mt5.orders_get(ticket=int(q["ticket"])):
            return True, GONE
        return answer(mt5.order_send({"action": mt5.TRADE_ACTION_REMOVE, "order": int(q["ticket"])}))
    p = one_position(q["ticket"])
    if p is None:
        return True, GONE
    if cmd == "close":
        return market(p.symbol, p.type != 0, q.get("volume") or p.volume, position=p.ticket)
    info = mt5.symbol_info(p.symbol)
    result = mt5.order_send({
        "action": mt5.TRADE_ACTION_SLTP, "position": p.ticket, "symbol": p.symbol,
        "sl": round(float(q.get("sl", 0)), info.digits), "tp": round(float(q.get("tp", 0)), info.digits),
    })
    return answer(result)


class Bridge:
    def __init__(self):
        self.up = False
        self.first = True
        self.want = {"charts": [], "watch": []}
        self.loaded = set()
        self.days = 30
        self.next_slow = 0.0
        self.next_day = 0.0
        self.day_closed = 0.0
        self.quotes = {}
        self.last = {}
        self.clock = 0

    def connect(self):
        if not self.first and not terminal_running():
            return False
        self.first = False
        if not mt5.initialize():
            return False
        self.loaded.clear()
        self.last.clear()
        self.quotes.clear()
        emit("symbols", list=symbol_list())
        return True

    def status(self, up, text=""):
        if up != self.up or not up:
            emit("status", up=up, text=text)
        self.up = up

    def changed(self, kind, value):
        """Emit only what differs from the last time."""
        if self.last.get(kind) != value:
            self.last[kind] = value
            emit(kind, data=value)

    def poll(self):
        if mt5.account_info() is None:
            mt5.shutdown()
            self.status(False, str(mt5.last_error()))
            return
        names = {s for s, _ in self.want["charts"]} | set(self.want["watch"])
        open_now = positions()
        names |= {p["symbol"] for p in open_now}
        slow = time.monotonic() >= self.next_slow
        for name in names:
            if name not in self.quotes:
                if not mt5.symbol_select(name, True):
                    continue
                self.quotes[name] = (None, None)
            tick = mt5.symbol_info_tick(name)
            if tick is None or not tick.bid:
                continue
            self.clock = max(self.clock, int(tick.time))
            key = (tick.bid, tick.ask)
            if key != self.quotes[name] or slow:
                self.quotes[name] = key
                day = rates(name, 86400, 1)
                opened = day[0][1] if day else 0
                emit("quote", symbol=name, last=tick.bid, ask=tick.ask,
                     chg=(tick.bid - opened) / opened * 100 if opened else 0.0)
                if slow:
                    emit("value", symbol=name, per_unit=per_unit(name, tick.ask))
        for symbol, seconds in self.want["charts"]:
            key = (symbol, seconds)
            if key not in self.loaded:
                mt5.symbol_select(symbol, True)
                got = rates(symbol, seconds, BARS)
                if got:
                    self.loaded.add(key)
                    emit("bars", symbol=symbol, tf=seconds, bars=got)
                elif self.last.get(key) != "none":
                    self.last[key] = "none"
                    emit("nodata", symbol=symbol, tf=seconds, text=str(mt5.last_error()[1]))
            else:
                # The previous candle may have closed since the last read.
                got = rates(symbol, seconds, 2)
                if got and self.last.get(key) != got:
                    self.last[key] = got
                    for b in got:
                        emit("bar", symbol=symbol, tf=seconds, bar=b)
        now = account()
        if now is not None and self.clock:
            now["day"] = self.clock // 86400
            # Reading history is the slow call, so only now and then.
            if time.monotonic() >= self.next_day or self.last.get("positions") != open_now:
                self.day_closed = today(self.clock)
                self.next_day = time.monotonic() + 1
            now["day_closed"] = self.day_closed
        self.changed("account", now)
        self.changed("positions", open_now)
        self.changed("orders", resting())
        if slow:
            self.changed("deals", deals(self.days))
            self.next_slow = time.monotonic() + 3

    def handle(self, q):
        cmd = q.get("cmd")
        if cmd == "want":
            self.want = {"charts": [tuple(c) for c in q.get("charts", [])], "watch": q.get("watch", [])}
            self.loaded &= set(self.want["charts"])
        elif cmd == "history":
            self.days = max(1, min(int(q.get("days", 30)), 3650))
            self.next_slow = 0.0
        elif cmd in ORDERS:
            try:
                if not self.up:
                    ok, text = False, "MetaTrader 5 is not connected."
                else:
                    ok, text = trade(q)
            except Exception as error:  # A failed order must always be answered.
                ok, text = False, str(error)
            emit("result", id=q.get("id", 0), ok=ok, text=text)
            self.next_slow = 0.0
        elif cmd == "refresh":
            self.next_slow = 0.0


def work():
    """An extra process that only sends orders, so a bulk action goes out side by side."""
    ready = False
    if terminal_running():
        ready = bool(mt5.initialize())
    for line in sys.stdin:
        try:
            q = json.loads(line)
            if q.get("cmd") not in ORDERS:
                continue
        except (ValueError, AttributeError) as error:
            print("bad request: %s" % error, file=sys.stderr)
            continue
        try:
            ready = ready or bool(mt5.initialize())
            ok, text = trade(q) if ready else (False, "MetaTrader 5 is not connected.")
            if not ok and mt5.account_info() is None:
                mt5.shutdown()
                ready = False
        except Exception as error:  # A failed order must always be answered.
            ok, text = False, str(error)
        emit("result", id=q.get("id", 0), ok=ok, text=text)
    mt5.shutdown()


def read_stdin(q):
    for line in sys.stdin:
        q.put(line)
    q.put(None)


def main():
    if "--orders" in sys.argv:
        work()
        return
    lines = queue.Queue()
    threading.Thread(target=read_stdin, args=(lines,), daemon=True).start()
    bridge = Bridge()
    retry = 0.0
    while True:
        try:
            line = lines.get(timeout=0.015 if bridge.up else 1.0)
            while True:
                if line is None:
                    mt5.shutdown()
                    return
                try:
                    bridge.handle(json.loads(line))
                except (ValueError, KeyError, TypeError) as error:
                    print("bad request: %s" % error, file=sys.stderr)
                line = lines.get_nowait()
        except queue.Empty:
            pass
        try:
            if not bridge.up and time.monotonic() >= retry:
                if bridge.connect():
                    bridge.status(True)
                else:
                    bridge.status(False, str(mt5.last_error()))
                    retry = time.monotonic() + 5
            if bridge.up:
                bridge.poll()
        except Exception as error:  # Keep serving; say what broke.
            bridge.status(False, str(error))
            retry = time.monotonic() + 5


if __name__ == "__main__":
    main()
