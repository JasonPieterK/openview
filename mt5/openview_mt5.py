"""OpenView's link to MetaTrader 5: JSON lines on stdin (requests) and stdout (events).

Uses the official MetaTrader5 package, which attaches to the terminal on this computer
and its saved login. OpenView starts this program; it ends when OpenView closes.
"""

import json
import os
import queue
import re
import sys
import tempfile
import threading
import time
from datetime import datetime, timedelta, timezone

import MetaTrader5 as mt5

MAGIC = 560142
# Points the price may move against a market order that names no limit of its own.
DEVIATION = 20
FRAMES = {
    60: "M1", 120: "M2", 180: "M3", 240: "M4", 300: "M5", 360: "M6", 600: "M10", 720: "M12", 900: "M15",
    1200: "M20", 1800: "M30", 3600: "H1", 7200: "H2", 10800: "H3", 14400: "H4", 21600: "H6", 28800: "H8",
    43200: "H12", 86400: "D1", 604800: "W1", 2592000: "MN1",
}
# Seconds without a price, while other markets move, after which a symbol is taken for dead.
DEAD = 5 * 86400
# Names of the markets that OpenView keeps on top, whose live variant it has to find.
TOP = ("XAUUSD", "GOLD", "XAGUSD", "SILVER", "BTCUSD", "BITCOIN", "USOIL", "XTIUSD", "WTI", "USCRUDE", "OILCASH", "CRUDEOIL", "SPOTCRUDE")
# Price changes sent in one answer at the most, the newest of those asked for.
TICKS = 60000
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


# Lines of one look at the terminal, sent as one; None while each goes out by itself.
_held = None


def emit(ev, **fields):
    global _held
    fields["ev"] = ev
    line = json.dumps(fields, separators=(",", ":")) + "\n"
    if _held is None:
        sys.stdout.write(line)
        sys.stdout.flush()
    else:
        _held.append(line)


def flush():
    """Send what `together` holds so far, ahead of slower work."""
    if _held:
        sys.stdout.write("".join(_held))
        sys.stdout.flush()
        _held.clear()


def log(what):
    """When a change of account went through its steps. OpenView drops stderr, so a file."""
    try:
        path = os.path.join(tempfile.gettempdir(), "openview-mt5.log")
        big = os.path.exists(path) and os.path.getsize(path) > 100_000
        with open(path, "w" if big else "a", encoding="utf-8") as f:
            f.write("%s %s\n" % (datetime.now().isoformat(timespec="milliseconds"), what))
    except OSError:
        pass


class together:
    """What is emitted inside goes out in one piece at the end, so OpenView wakes once."""

    def __enter__(self):
        global _held
        _held = []

    def __exit__(self, *_):
        global _held
        lines, _held = _held, None
        if lines:
            sys.stdout.write("".join(lines))
            sys.stdout.flush()


def terminal_running():
    """True when a terminal process exists, so a retry never reopens one the person closed."""
    if sys.platform != "win32":
        return True
    import subprocess  # Only here: the other helpers never need it.

    out = subprocess.run(
        ["tasklist", "/FI", "IMAGENAME eq terminal64.exe", "/NH"],
        capture_output=True, text=True, creationflags=0x08000000,
    ).stdout
    return "terminal64.exe" in out


def last_seen(s):
    """When a symbol last had a price; 0 when it never did."""
    if s.time:
        return s.time
    # Outside Market Watch the terminal does not say, but the daily candles do.
    if s.name.upper().lstrip("#.").startswith(TOP):
        got = mt5.copy_rates_from_pos(s.name, mt5.TIMEFRAME_D1, 0, 1)
        if got is not None and len(got):
            # The day's candle opened at midnight; its last price came later that day.
            return int(got[0]["time"]) + 86400
    return 0


def symbol_list(probe):
    """Every symbol of the broker, also those that are quoted but not traded."""
    got = mt5.symbols_get() or []
    seen = {s.name: probe(s) for s in got}
    newest = max(seen.values(), default=0)
    out = []
    for s in got:
        # Nothing is claimed of a symbol that was not looked into.
        looked = seen[s.name] or (newest and s.name.upper().lstrip("#.").startswith(TOP))
        live = newest - seen[s.name] < DEAD if looked else None
        out.append({
            "name": s.name, "path": s.path, "desc": s.description, "digits": s.digits,
            "min": s.volume_min, "max": s.volume_max, "step": s.volume_step,
            "watch": bool(s.visible), "quote_only": s.trade_mode == 0, "live": live,
        })
    return out


def columns(got, names):
    """The named columns of what the terminal returned, as plain lists."""
    if hasattr(got, "dtype"):
        return [got[n].tolist() for n in names]
    return [[r[n] for r in got] for n in names]


def rates(symbol, seconds, count):
    frame = getattr(mt5, "TIMEFRAME_" + FRAMES.get(seconds, "M15"))
    names = ("time", "open", "high", "low", "close", "tick_volume")
    got = mt5.copy_rates_from_pos(symbol, frame, 0, count)
    out = [] if got is None or not len(got) else [list(r) for r in zip(*columns(got, names))]
    # Some brokers send no monthly history; the months can be built from days.
    if not out and seconds == 2592000:
        days = mt5.copy_rates_from_pos(symbol, mt5.TIMEFRAME_D1, 0, min(count * 31, 20000))
        out = months([] if days is None or not len(days) else list(zip(*columns(days, names))))[-count:]
    return out


def changes(got):
    """Price changes as (milliseconds, price): the bid, as on MetaTrader's own charts."""
    if got is None or not len(got):
        return []
    return [(int(t), b or l) for t, b, l in zip(*columns(got, ("time_msc", "bid", "last"))) if b or l]


def when(seconds):
    return datetime.fromtimestamp(seconds, timezone.utc)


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


def account(a, t):
    """From what `account_info` and `terminal_info` gave."""
    if a is None or t is None:
        return None
    return {
        "login": a.login, "server": a.server, "name": getattr(a, "name", ""), "currency": a.currency, "leverage": a.leverage,
        "balance": a.balance, "equity": a.equity, "margin": a.margin, "free": a.margin_free, "profit": a.profit,
        "demo": a.trade_mode == 0,
        "trade_allowed": bool(t.trade_allowed and a.trade_allowed and not t.tradeapi_disabled),
        "ping": round(getattr(t, "ping_last", 0) / 1000.0),
    }


# A line of the terminal's journal for each log in that went through.
AUTHORIZED = re.compile(r"'(\d+)': authorized on (.+?)(?= through |\r|\n|$)")
# The journal is one file a day; this many of the newest, and this much of each, are read.
DAYS, TAIL = 120, 2 * 1024 * 1024
# And for each one refused: the terminal no longer has that account, or its password.
REFUSED = re.compile(r"'(\d+)': authorization on (.+?) failed \(Invalid account")


# The line for an account the person removed from the terminal: server first, then number.
DELETED = re.compile(r"account '([^'\r\n]+)' - '(\d+)' has been deleted")
# What each journal file said, newest first, kept until its size changes.
_journal = {}


def journal(path):
    """((number, server), pattern) for each account line of one journal file, newest first."""
    size = os.path.getsize(path)
    if _journal.get(path, (None,))[0] != size:
        with open(path, "rb") as f:
            wide = f.read(2) == b"\xff\xfe"
            # Two bytes a letter, so the start stays even.
            f.seek(max(0, size - TAIL) & ~1)
            text = f.read().decode("utf-16-le" if wide else "utf-8", "replace")
        found = [(m.start(), (int(m[1]), m[2]), kind) for kind in (AUTHORIZED, REFUSED) for m in kind.finditer(text)]
        found += [(m.start(), (int(m[2]), m[1]), DELETED) for m in DELETED.finditer(text)]
        found.sort(key=lambda f: f[0], reverse=True)
        _journal[path] = (size, [f[1:] for f in found])
    return _journal[path][1]


def seen_accounts(folder):
    """(number, server) of the accounts this terminal has logged in to, the newest first, and of
    those deleted from it since, from its own journal. The file where it keeps passwords is
    never opened."""
    out, gone, said = [], [], set()
    try:
        logs = os.path.join(folder, "logs")
        names = sorted((n for n in os.listdir(logs) if n.endswith(".log")), reverse=True)[:DAYS]
        for name in names:
            # Newest first, so that the last word on each account is the one that counts.
            for account, kind in journal(os.path.join(logs, name)):
                if account not in said:
                    said.add(account)
                    if kind is AUTHORIZED:
                        out.append(account)
                    elif kind is DELETED:
                        gone.append(account)
    except OSError:
        pass
    return out[:50], gone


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


def margin(symbol, buy, volume, price):
    """The margin an order would take, or None when the terminal cannot say."""
    if not price:
        tick = mt5.symbol_info_tick(symbol)
        price = (tick.ask if buy else tick.bid) if tick is not None else 0
    if not price:
        return None
    return mt5.order_calc_margin(mt5.ORDER_TYPE_BUY if buy else mt5.ORDER_TYPE_SELL, symbol, float(volume), float(price))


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
        "time": int(getattr(o, "time_setup", 0)),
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


def market(symbol, buy, volume, position=None, sl=0.0, tp=0.0, deviation=None):
    info = mt5.symbol_info(symbol)
    tick = mt5.symbol_info_tick(symbol)
    if info is None or tick is None:
        return False, "No price for %s." % symbol
    request = {
        "action": mt5.TRADE_ACTION_DEAL, "symbol": symbol, "volume": float(volume),
        "type": mt5.ORDER_TYPE_BUY if buy else mt5.ORDER_TYPE_SELL,
        "price": tick.ask if buy else tick.bid, "deviation": DEVIATION if deviation is None else int(deviation), "magic": MAGIC,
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
    # The order names the account it was made on; a missing one never matches.
    if who() != (q.get("login"), q.get("server")):
        return False, "Order not sent: MetaTrader 5 is not on the account this order was made for. Check the account, then try again."
    cmd = q["cmd"]
    if cmd == "order":
        mt5.symbol_select(q["symbol"], True)
        return market(q["symbol"], q["side"] == "buy", q["volume"], sl=q.get("sl", 0), tp=q.get("tp", 0), deviation=q.get("deviation"))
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
    ok, why = answer(result)
    least = getattr(info, "trade_stops_level", 0) * getattr(info, "point", 0.0)
    if not ok and result is not None and result.retcode == 10016 and least > 0:
        why += " This broker wants it at least %.*f from the price." % (info.digits, least)
    return ok, why


def log_in(q):
    """Log the terminal in to another account. With no password it uses the one it has saved."""
    more = {"server": str(q["server"])} if q.get("server") else {}
    if q.get("password"):
        more["password"] = str(q["password"])
    if mt5.login(int(q["account"]), timeout=20000, **more):
        return True, ""
    return False, "MetaTrader 5 did not log in: %s. Check the number, password and server." % mt5.last_error()[1]


def who():
    """The account the terminal is logged in to, or None while it is not."""
    a = mt5.account_info()
    return (a.login, a.server) if a is not None and a.login else None


# Seconds between two looks at the prices of the charts and open trades, while they move and
# when they have stood still for a while; between two at a symbol that is only in the watch
# list; and between two at the account and its trades, while a price of theirs moves and else.
LOOK, CALM, ASLEEP = 0.02, 0.05, 0.1
WATCH = 0.04
# Seconds without an account, while the terminal runs, before the link to it is opened afresh.
GAP = 3.0
TRADES, TRADES_CALM = 0.04, 0.1
# Seconds after an order in which the trades are read at every look.
RUSH = 1.0


class Bridge:
    """The quick helper: prices, the account and its trades. It never reads a long history."""

    def __init__(self):
        self.up = False
        self.said = None
        self.first = True
        self.want = {"charts": [], "front": [], "watch": [], "ticks": []}
        self.next_slow = 0.0
        self.next_day = 0.0
        self.day_closed = 0.0
        self.told = None  # the accounts last sent
        self.checked = (0.0, False)  # until when, and whether the terminal runs
        self.reset()

    def reset(self):
        self.who = None
        self.lost = 0.0
        self.quotes = {}
        self.sent = {}  # symbol: the last price change sent, and how many shared its moment
        self.last = {}
        self.clock = 0
        self.turn = 0
        self.held = None
        self.open = []
        self.terminal = None
        self.next_watch = 0.0
        self.trades_at = 0.0
        self.rush_until = 0.0
        self.stirred = False  # a price of an open trade moved since the trades were read
        self.settle = 0.0
        self.moved = time.monotonic()
        self.valued = {}

    def running(self):
        """`terminal_running`, which is slow, asked once a second at the most."""
        at = time.monotonic()
        if at >= self.checked[0]:
            self.checked = (at + 1.0, terminal_running())
        return self.checked[1]

    def connect(self):
        # Asked afresh, not cached: initialize() would start a terminal the person just closed.
        if not self.first and not terminal_running():
            return False
        self.first = False
        if not mt5.initialize():
            return False
        now = who()
        if now is None:
            return False
        self.reset()
        self.hello(now)
        return True

    def hello(self, now):
        """Everything after this line belongs to this account."""
        self.who = now
        self.next_slow = 0.0
        log("hello")
        emit("hello", login=now[0], server=now[1])
        info = mt5.account_info()
        if info is not None:
            # The account and its trades go out before the journal is read.
            self.trades(info, time.monotonic(), False)
            flush()
            log("account")
        self.told = None
        self.scan(self.terminal and self.terminal[1] or mt5.terminal_info())

    def scan(self, info):
        """Send the accounts of the journal when they changed."""
        got = seen_accounts(getattr(info, "data_path", "") or "")
        if got != self.told:
            self.told = got
            emit("seen", accounts=got[0], gone=got[1])

    def status(self, up, text=""):
        if up != self.up or text != self.said:
            emit("status", up=up, text=text)
        self.up, self.said = up, text

    def changed(self, kind, value):
        """Emit only what differs from the last time."""
        if self.last.get(kind) != value:
            self.last[kind] = value
            emit(kind, data=value)

    def poll(self):
        with together():
            self.look()

    def look(self):
        info = mt5.account_info()
        now = (info.login, info.server) if info is not None and info.login else None
        if now is None:
            # Between two logins the terminal has no account for a moment: look again at once,
            # and give up the link only when that lasts or the terminal is gone.
            at = time.monotonic()
            if not self.lost:
                self.lost = at
                log("lost")
            if at - self.lost > GAP or (at - self.lost > 1.0 and not self.running()):
                mt5.shutdown()
                self.status(False, str(mt5.last_error()))
            return
        self.lost = 0.0
        if now != self.who:
            self.reset()
            self.hello(now)
        at = time.monotonic()
        # The trades go out first: an order's outcome never waits for prices, candles or the journal.
        if at >= self.next_slow or at < self.rush_until or at >= self.trades_at + (TRADES if self.stirred else TRADES_CALM):
            self.trades(info, at, at >= self.next_slow)
            flush()
        slow = at >= self.next_slow  # also when the read above found a new symbol
        front = list(dict.fromkeys(self.want["front"] + self.want["ticks"] + [p["symbol"] for p in self.open]))
        rest = []
        if slow or at >= self.next_watch:
            self.next_watch = at + WATCH
            rest = [n for n in self.want["watch"] if n not in front]
        # A long Market Watch takes turns, so that it never holds up the charts.
        if len(rest) > 12 and not slow:
            some = min(max(12, (len(rest) + 1) // 2), 24)
            part = [rest[(self.turn + i) % len(rest)] for i in range(some)]
            self.turn = (self.turn + some) % len(rest)
            rest = part
        moved = set()
        for name in front + rest:
            tick = mt5.symbol_info_tick(name)
            if tick is None or not (tick.bid or tick.last):
                continue
            self.clock = max(self.clock, int(tick.time))
            key = (tick.bid or tick.last, tick.ask or tick.last, getattr(tick, "time_msc", 0))
            before = self.quotes.get(name)
            if key == before:
                continue
            self.quotes[name] = key
            moved.add(name)
            if before is None or key[:2] != before[:2]:
                emit("quote", symbol=name, last=key[0], ask=key[1])
            if name in self.want["ticks"]:
                self.stream(name, tick)
        if moved:
            self.moved = time.monotonic()
        for name in front if slow else moved:
            if name in self.quotes and (slow or name not in self.valued):
                worth = per_unit(name, self.quotes[name][1])
                if self.valued.get(name) != worth:
                    self.valued[name] = worth
                    emit("value", symbol=name, per_unit=worth)
        for symbol, seconds in self.want["charts"]:
            if symbol not in moved and not slow:
                continue
            key = (symbol, seconds)
            # The previous candle may have closed since the last read.
            got = rates(symbol, seconds, 2)
            if got and self.last.get(key) != got:
                self.last[key] = got
                for b in got:
                    emit("bar", symbol=symbol, tf=seconds, bar=b)
        if moved & {p["symbol"] for p in self.open}:
            self.stirred = True
        if slow:
            self.next_slow = time.monotonic() + 3
            self.scan(self.terminal and self.terminal[1] or mt5.terminal_info())

    def trades(self, info, at, slow):
        """The account, its open trades and its waiting orders."""
        self.trades_at = at
        self.stirred = False
        # Whether trading is allowed changes by hand only.
        if slow or self.terminal is None or self.terminal[1] is None or at >= self.terminal[0]:
            self.terminal = (at + 0.5, mt5.terminal_info())
        open_now = positions()
        if {p["symbol"] for p in open_now} - {p["symbol"] for p in self.open}:
            # Its price and what a move is worth are wanted at once.
            self.next_slow = 0.0
        self.open = open_now
        if not self.clock:
            # The first account event must carry the broker's day, or the daily loss limit is off.
            names = [p["symbol"] for p in open_now] + self.want["front"] + self.want["watch"]
            self.clock = max((int(t.time) for t in map(mt5.symbol_info_tick, names) if t is not None), default=0)
        state = account(info, self.terminal[1])
        if state is not None and self.clock:
            state["day"] = self.clock // 86400
            # Reading the day's deals is the slow call: every second, and at once after a trade.
            held = [(p["ticket"], p["volume"]) for p in open_now]
            if held != self.held:
                self.held = held
                self.settle = time.monotonic() + 2
                self.next_day = 0.0
            if time.monotonic() >= self.next_day:
                self.day_closed = today(self.clock)
                self.next_day = time.monotonic() + (0.2 if time.monotonic() < self.settle else 1)
            state["day_closed"] = self.day_closed
        self.changed("account", state)
        self.changed("positions", open_now)
        self.changed("orders", resting())

    def stream(self, name, tick):
        """The price changes since the last ones sent, for tick charts."""
        now = int(getattr(tick, "time_msc", 0) or tick.time * 1000)
        # A little overlap at first, so that nothing is lost between the past and now.
        since, same = self.sent.get(name, (now - 5000, 0))
        new = [c for c in changes(mt5.copy_ticks_from(name, when(since // 1000), 5000, mt5.COPY_TICKS_ALL)) if c[0] >= since]
        at_edge = sum(1 for c in new if c[0] == since)
        new = [c for c in new if c[0] > since] if at_edge <= same else new[same:]
        if not new:
            # A broker without tick history still shows its newest price.
            if now < since or (now == since and same):
                return
            new = [(now, tick.bid or tick.last)]
        edge = new[-1][0]
        self.sent[name] = (edge, sum(1 for c in new if c[0] == edge) + (same if edge == since else 0))
        emit("ticks", symbol=name, t=[c[0] for c in new], p=[c[1] for c in new])

    def rest(self):
        """How long to wait for the next look: long once every market stands still."""
        if not self.up:
            return 0.2
        if time.monotonic() < self.rush_until:
            return LOOK
        still = time.monotonic() - self.moved
        return LOOK if still < 10 else CALM if still < 60 else ASLEEP

    def handle(self, q):
        cmd = q.get("cmd")
        if cmd == "want":
            self.want = {"charts": [tuple(c) for c in q.get("charts", [])]}
            for key in ("front", "watch", "ticks"):
                self.want[key] = q.get(key, [])
            self.sent = {n: s for n, s in self.sent.items() if n in self.want["ticks"]}
            self.next_slow = 0.0
        elif cmd in ORDERS:
            try:
                if not self.up or self.lost:
                    ok, text = False, "MetaTrader 5 is not connected."
                else:
                    ok, text = trade(q)
            except Exception as error:  # A failed order must always be answered.
                ok, text = False, str(error)
            emit("result", id=q.get("id", 0), ok=ok, text=text)
            self.rush_until = time.monotonic() + RUSH
        elif cmd == "switch":
            try:
                ok, text = log_in(q)
            except Exception as error:  # It must always be answered, and never shows the password.
                ok, text = False, type(error).__name__
            emit("switched", ok=ok, text=text)
            self.next_slow = 0.0
        elif cmd == "refresh":
            self.rush_until = time.monotonic() + RUSH
        elif cmd == "cost":
            got = margin(q["symbol"], q["side"] == "buy", q["volume"], q.get("price")) if self.up else None
            emit("cost", symbol=q["symbol"], side=q["side"], volume=q["volume"], margin=got)


class History:
    """The slow helper: whole histories, the list of symbols and past deals. Reading those can
    take the terminal seconds, which must not hold up the prices."""

    def __init__(self):
        self.up = False
        self.who = None
        self.charts = {}  # (symbol, seconds): how a chart's candles are coming along
        self.opens = []
        self.selected = set()
        self.asks = []
        self.days = 30
        self.told = None  # whether the quick helper found the terminal
        self.reset()

    def reset(self):
        self.next_symbols = time.monotonic() + 0.5
        self.next_deals = 0.0
        self.deals_until = 0.0
        self.last_deals = None
        self.last_symbols = None
        self.total = -1
        self.seen = {}
        self.opened = {}  # symbol: its day and opening price, and when to look again
        self.selected.clear()
        for c in self.charts.values():
            c.update(at=0.0, sent=None, grew=time.monotonic(), wait=0.2, whole=None, told=False)

    def emit(self, ev, **fields):
        emit(ev, login=self.who[0] if self.who else 0, **fields)

    def handle(self, q):
        cmd = q.get("cmd")
        if cmd == "want":
            old, self.charts = self.charts, {}
            now = time.monotonic()
            for symbol, seconds, count, again in q.get("charts", []):
                c = old.get((symbol, seconds)) or {"count": 0, "at": 0.0, "sent": None, "grew": now, "wait": 0.2, "whole": None, "told": False}
                if count > c["count"]:
                    c.update(count=count, at=0.0, grew=now, wait=0.2, whole=None)
                if again:
                    c.update(at=0.0, sent=None)
                self.charts[symbol, seconds] = c
            self.opens = q.get("opens", [])
            for name in q.get("select", []):
                if name not in self.selected:
                    self.selected.add(name)
                    mt5.symbol_select(name, True)
        elif cmd == "terminal":
            self.told = bool(q.get("up"))
        elif cmd == "ticks":
            self.asks.append(q)
        elif cmd == "history":
            self.days = max(1, min(int(q.get("days", 30)), 3650))
            self.next_deals = 0.0
        elif cmd in ("deals", "refresh"):
            # The deal is written a moment after the trade is gone.
            self.next_deals = 0.0
            self.deals_until = time.monotonic() + 3
        elif cmd == "select":
            mt5.symbol_select(q["symbol"], bool(q.get("on")))
            self.next_symbols = 0.0
        elif cmd == "symbols":
            self.next_symbols = min(self.next_symbols, time.monotonic() + 0.1)
        elif cmd == "reset":
            self.asks.clear()
            self.reset()

    def look(self):
        """One piece of work, the most wanted first. False when there was none."""
        now = time.monotonic()
        for (symbol, seconds), c in self.charts.items():
            if now >= c["at"]:
                self.chart(symbol, seconds, c)
                return True
        if self.asks:
            self.past(self.asks.pop(0))
            return True
        for name in self.opens:
            if now >= self.opened.get(name, (0, 0.0))[1]:
                day = rates(name, 86400, 1)
                if day and self.opened.get(name, (None,))[0] != day[0][:2]:
                    self.emit("open", symbol=name, open=day[0][1])
                self.opened[name] = (day[0][:2] if day else None, now + 30)
                return True
        if now >= self.next_symbols:
            self.symbols(now)
            return True
        if now >= self.next_deals:
            got = deals(self.days)
            if got != self.last_deals:
                self.last_deals = got
                self.emit("deals", data=got)
            self.next_deals = time.monotonic() + (0.3 if now < self.deals_until else 30)
            return True
        return False

    def chart(self, symbol, seconds, c):
        """The terminal answers with what it has while it still downloads the rest, so a chart
        is read again until it is whole or has stopped growing."""
        got = rates(symbol, seconds, c["count"])
        now = time.monotonic()
        # The newest candle moves all the time; the quick helper sends that one.
        shape = (len(got), got[0][0], hash(tuple(b[0] for b in got)), hash(tuple(b[4] for b in got[:-1]))) if got else None
        if shape != c["sent"]:
            c.update(sent=shape, grew=now, wait=0.2)
            self.emit("bars", symbol=symbol, tf=seconds, bars=got)
        elif not got and now - c["grew"] > 4 and not c["told"]:
            c["told"] = True
            self.emit("nodata", symbol=symbol, tf=seconds, text=str(mt5.last_error()[1]))
        if len(got) >= c["count"]:
            # Whole; two more looks fill a hole that the terminal closes late.
            c["whole"] = c["whole"] or now
            c["at"] = next((c["whole"] + s for s in (5, 30) if now < c["whole"] + s), float("inf"))
        elif now - c["grew"] < 120:
            c["wait"] = min(c["wait"] * 1.5, 5.0)
            c["at"] = now + c["wait"]
        else:
            c["at"] = now + 60

    def past(self, q):
        """Price changes before a moment, the newest of them if there are too many."""
        symbol, span = q["symbol"], int(q.get("span", 900))
        before = q.get("before")
        new, start = [], 0
        try:
            if before is None:
                tick = mt5.symbol_info_tick(symbol)
                end = (int(tick.time) if tick is not None and tick.time else int(time.time())) + 2
            else:
                end = before / 1000.0
            start = int(end - span) * 1000
            got = changes(mt5.copy_ticks_range(symbol, when(end - span), when(end + 1), mt5.COPY_TICKS_ALL))
            new = [c for c in got if start <= c[0] and (before is None or c[0] < before)]
            if len(new) > TICKS:
                new = new[-TICKS:]
                # Whole moments only, so that the next answer ends where this one begins.
                edge = new[0][0]
                new = [c for c in new if c[0] > edge]
                start = edge + 1
        except Exception as error:  # An answer must come, or the chart waits for ever.
            print("ticks: %s" % error, file=sys.stderr)
        self.emit("past", symbol=symbol, before=before, **{"from": start}, t=[c[0] for c in new], p=[c[1] for c in new])

    def probe(self, s):
        """`last_seen`, asking the terminal at most every ten minutes."""
        if s.time:
            return s.time
        at, was = self.seen.get(s.name, (0.0, 0))
        if time.monotonic() >= at:
            was = last_seen(s)
            # No price at all may mean that the terminal is still fetching.
            self.seen[s.name] = (time.monotonic() + (600 if was else 15), was)
        return was

    def symbols(self, now):
        listed = symbol_list(self.probe)
        if listed != self.last_symbols:
            self.last_symbols = listed
            self.emit("symbols", list=listed)
        # Brokers list thousands, so the time this takes sets how often it is done.
        took = time.monotonic() - now
        self.next_symbols = time.monotonic() + min(max(5.0, took * 100), 60.0)

    def step(self):
        """Notice another login, then work. Says how long to wait."""
        now = who()
        if now is None:
            self.up = False
            return 0.2
        if now != self.who:
            self.who = now
            self.reset()
        return 0.0 if self.look() else self.rest()

    def rest(self):
        """Until the next piece of work is due; a request ends the wait. Long enough to be
        no work, short enough to notice another login."""
        due = [c["at"] for c in self.charts.values()] + [self.opened.get(n, (0, 0.0))[1] for n in self.opens]
        return min(max(min(due + [self.next_symbols, self.next_deals]) - time.monotonic(), 0.02), 0.5)


def history():
    """Runs `History` until OpenView closes."""
    lines = queue.Queue()
    threading.Thread(target=read_stdin, args=(lines,), daemon=True).start()
    h = History()
    wait = 0.0
    while True:
        try:
            line = lines.get(timeout=wait) if wait else lines.get_nowait()
            while True:
                if line is None:
                    mt5.shutdown()
                    return
                try:
                    h.handle(json.loads(line))
                except (ValueError, KeyError, TypeError) as error:
                    print("bad request: %s" % error, file=sys.stderr)
                line = lines.get_nowait()
        except queue.Empty:
            pass
        try:
            if not h.up:
                # The quick helper starts the terminal; this one only joins it, and does not
                # look for it while that one says it is not there.
                if h.told is False:
                    wait = 30.0
                    continue
                h.up = terminal_running() and bool(mt5.initialize())
                wait = 0.0 if h.up else 1.0
                if not h.up:
                    continue
            wait = h.step()
        except Exception as error:  # Keep serving.
            print("history: %s" % error, file=sys.stderr)
            h.up, wait = False, 1.0


def work():
    """An extra process that only sends orders, so a bulk action goes out side by side."""
    ready = False
    if terminal_running():
        ready = bool(mt5.initialize())
    emit("ready")
    for line in sys.stdin:
        try:
            q = json.loads(line)
            if q.get("cmd") not in ORDERS:
                continue
        except (ValueError, AttributeError) as error:
            print("bad request: %s" % error, file=sys.stderr)
            continue
        try:
            ready = ready or (terminal_running() and bool(mt5.initialize()))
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
    if "--history" in sys.argv:
        history()
        return
    lines = queue.Queue()
    threading.Thread(target=read_stdin, args=(lines,), daemon=True).start()
    bridge = Bridge()
    retry = 0.0
    while True:
        try:
            line = lines.get(timeout=bridge.rest())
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
                    # A running terminal may have an account any moment.
                    retry = time.monotonic() + (0.25 if bridge.running() else 5)
            if bridge.up:
                bridge.poll()
        except Exception as error:  # Keep serving; say what broke.
            bridge.status(False, str(error))
            retry = time.monotonic() + 0.5


if __name__ == "__main__":
    main()
