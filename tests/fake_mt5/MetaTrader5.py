"""A pretend MetaTrader 5 for tests. It never talks to a broker."""

import calendar
import json
import math
import os
import tempfile
import time
from types import SimpleNamespace as NS

TRADE_ACTION_DEAL, TRADE_ACTION_PENDING, TRADE_ACTION_SLTP, TRADE_ACTION_MODIFY, TRADE_ACTION_REMOVE = 1, 5, 6, 7, 8
ORDER_TYPE_BUY_LIMIT, ORDER_TYPE_SELL_LIMIT, ORDER_TYPE_BUY_STOP, ORDER_TYPE_SELL_STOP = 2, 3, 4, 5
ORDER_TYPE_BUY, ORDER_TYPE_SELL, ORDER_TIME_GTC = 0, 1, 0
ORDER_FILLING_FOK, ORDER_FILLING_IOC, ORDER_FILLING_RETURN = 0, 1, 2
COPY_TICKS_ALL = -1
_SECS = dict(M1=60, M2=120, M3=180, M4=240, M5=300, M6=360, M10=600, M12=720, M15=900, M20=1200, M30=1800, H1=3600,
             H2=7200, H3=10800, H4=14400, H6=21600, H8=28800, H12=43200, D1=86400, W1=604800, MN1=2592000)
for _n in _SECS:
    globals()["TIMEFRAME_" + _n] = _n


def _ctl():
    """What a test changes while the helper runs, from the file named in FAKE_CONTROL:
    login, server, balance, out (logged out), symbols, bars (candles downloaded so far; a list grows by one
    entry per read), ticks (false: the broker keeps none), slow (seconds each history read takes)."""
    try:
        with open(os.environ["FAKE_CONTROL"]) as f:
            return json.load(f)
    except (KeyError, OSError, ValueError):
        return {}


_reads = {}

_positions, _deals, _next = [], [], [1000]
_orders = []
# Helpers started by one app share one pretend account, as they would one terminal.
_FILE = os.path.join(tempfile.gettempdir(), "fake_mt5_%d.json" % os.getppid())


def _load():
    try:
        with open(_FILE) as f:
            got = json.load(f)
    except (OSError, ValueError):
        # An account that starts with trades: "seed" in the control file lists them.
        seed = _ctl().get("seed")
        if seed and not _positions:
            for k, s in enumerate(seed):
                _positions.append(NS(**dict(dict(ticket=5000 + k, symbol="XAUUSD", type=0, volume=0.1, price_open=2000.0, price_current=2000.0, sl=0.0, tp=0.0,
                                                 profit=0.0, swap=0.0, time=int(time.time()) - 3600 + k), **s)))
            _next[0] = 5000 + len(seed)
        # And past deals: how long ago in seconds, and what each made.
        if not _deals:
            for k, (ago, profit) in enumerate(_ctl().get("past", [])):
                _deals.append(NS(ticket=100 + k, position_id=100 + k, symbol="XAUUSD", type=1, entry=1, volume=0.1, price=2000.0,
                                 profit=profit, commission=0.0, swap=0.0, time=int(time.time()) - ago))
        # Whole closed trades for the videos: how long ago each closed, and what it made.
        if not _deals:
            for k, (ago, profit) in enumerate(_ctl().get("pairs", [])):
                for entry, kind, price, at in ((0, k % 2, 2000.0, ago + 1800), (1, 1 - k % 2, 2000.0 + (profit / 10 if k % 2 == 0 else -profit / 10), ago)):
                    _deals.append(NS(ticket=200 + 2 * k + entry, position_id=200 + k, symbol="XAUUSD", type=kind, entry=entry, volume=0.1, price=price,
                                     profit=float(profit) if entry else 0.0, commission=-0.7, swap=0.0, time=int(time.time()) - at))
        return
    _positions[:] = [NS(**p) for p in got["positions"]]
    _deals[:] = [NS(**d) for d in got["deals"]]
    _orders[:] = [NS(**o) for o in got.get("orders", [])]
    _next[0] = got["next"]


def _follow():
    """Prices and profits as they are now."""
    now = _price(int(time.time() * 1000))
    for p in _positions:
        p.price_current = now if p.type == 0 else now + 0.5
        p.profit = round((p.price_current - p.price_open) * (1 if p.type == 0 else -1) * 100.0 * p.volume, 2)


def _save():
    with open(_FILE + ".new", "w") as f:
        json.dump({"positions": [vars(p) for p in _positions], "deals": [vars(d) for d in _deals], "orders": [vars(o) for o in _orders], "next": _next[0]}, f)
    os.replace(_FILE + ".new", _FILE)


def _locked(change):
    """Run one change with the account to itself."""
    lock = _FILE + ".lock"
    while True:
        try:
            os.close(os.open(lock, os.O_CREAT | os.O_EXCL))
            break
        except FileExistsError:
            time.sleep(0.001)
    try:
        _load()
        if os.environ.get("FAKE_MOVE"):
            _follow()
        got = change()
        _save()
        return got
    finally:
        os.remove(lock)


def initialize():
    return True


for _old in (_FILE, _FILE + ".lock"):
    # A new app must not inherit an old one that had the same process id.
    if os.path.exists(_old) and time.time() - os.path.getmtime(_old) > 300:
        os.remove(_old)


def login(account, password=None, server=None, timeout=0):
    """As the terminal: an account it has saved needs no password."""
    if password == "wrong" or (password is None and not server):
        return False
    path = os.environ["FAKE_CONTROL"]
    with open(path + ".login", "w") as f:
        json.dump(dict(_ctl(), login=account, server=server), f)
    os.replace(path + ".login", path)
    return True


def shutdown():
    pass


def last_error():
    return (1, "ok")


def account_info():
    c = _ctl()
    if c.get("out"):
        return None
    return NS(login=c.get("login", 1), server=c.get("server", "Demo-Server"), name=c.get("name", "Demo Account"), currency="USD", leverage=100, balance=c.get("balance", 10000.0),
              equity=c.get("balance", 10000.0) + sum(p.profit for p in _positions), margin=0.0, margin_free=c.get("balance", 10000.0), profit=sum(p.profit for p in _positions), trade_mode=0, trade_allowed=True)


def terminal_info():
    return NS(trade_allowed=os.environ.get("FAKE_ALGO", "1") == "1", tradeapi_disabled=False, data_path=os.environ.get("FAKE_DATA", ""))


_selected = set()


def _symbol(name, trade_mode=4, path="", visible=True, dead=False, quiet=False, digits=2):
    """`dead`: no price for weeks. `quiet`: outside Market Watch the terminal tells no time."""
    then = int(time.time()) - (30 * 86400 if dead else 0)
    visible = visible or name in _selected
    return NS(name=name, path=path or "Metals\\" + name, description=name + " test", digits=digits, volume_min=0.01, volume_max=50.0, volume_step=0.01,
              filling_mode=2, trade_mode=trade_mode, visible=visible, time=0 if quiet and not visible else then, dead=dead)


def _all():
    given = _ctl().get("symbols")
    return [_symbol(**s) for s in given] if given else [_symbol("XAUUSD"), _symbol("QUOTED", 0)]


def symbols_get():
    return _all()


def symbol_info(name):
    return next((s for s in _all() if s.name == name), _symbol(name))


def symbol_select(name, on):
    (_selected.add if on else _selected.discard)(name)
    return name != "NOPE"


def _price(ms):
    if not os.environ.get("FAKE_MOVE"):
        return 2000.0
    s = ms / 1000.0
    return round(1995.0 + 6.0 * math.sin(s / 1900.0) + 1.5 * math.sin(s / 71.0) + 0.4 * math.sin(s / 5.3) + 0.11 * (ms // 250 * 7919 % 7 - 3), 2)


def symbol_info_tick(name):
    s = symbol_info(name)
    given = _ctl().get("symbols")
    if s.dead or (given and all(g["name"] != name for g in given)):
        return NS(bid=0.0, ask=0.0, last=0.0, time=0, time_msc=0)
    ms = int(time.time() * 1000) // 250 * 250 if os.environ.get("FAKE_MOVE") else int(time.time()) * 1000
    p = _price(ms)
    return NS(bid=p, ask=p + 0.5, last=0.0, time=ms // 1000, time_msc=ms)


def _ticks(start, end):
    """Four price changes a second, weekends included."""
    if _ctl().get("ticks", True) is False or os.environ.get("FAKE_NO_TICKS"):
        return []
    end = min(end, int(time.time() * 1000))
    return [dict(time=ms // 1000, time_msc=ms, bid=_price(ms), ask=_price(ms) + 0.5, last=0.0) for ms in range(-(-start // 250) * 250, end + 1, 250)]


def copy_ticks_from(symbol, start, count, flags):
    return _ticks(int(start.timestamp() * 1000), int(time.time() * 1000))[:count]


def copy_ticks_range(symbol, start, end, flags):
    return _ticks(int(start.timestamp() * 1000), int(end.timestamp() * 1000) - 1)


def _open_time(frame, back):
    now = int(time.time())
    if frame == "MN1":
        d = time.gmtime(now)
        m = d.tm_year * 12 + d.tm_mon - 1 - back
        return calendar.timegm((m // 12, m % 12 + 1, 1, 0, 0, 0))
    step = _SECS[frame]
    return (now // step - back) * step


def copy_rates_from_pos(symbol, frame, start, count):
    c = _ctl()
    if frame == "MN1" and os.environ.get("FAKE_NO_MN"):
        return None
    if count > 10:
        time.sleep(c.get("slow", 0))
        have = c.get("bars", 10 ** 6)
        if isinstance(have, list):
            # Each read finds a little more of the history downloaded.
            n = _reads[symbol, frame] = _reads.get((symbol, frame), -1) + 1
            have = have[min(n, len(have) - 1)]
        count = min(count, have)
    if symbol_info(symbol).dead and count <= 10:
        return [dict(time=int(time.time()) - 30 * 86400, open=1.0, high=1.0, low=1.0, close=1.0, tick_volume=1)]
    wave = lambda i: _price(i * 1000)
    out = []
    for i in range(count):
        t = _open_time(frame, count - 1 - i)
        o, now = wave(t), min(t + _SECS[frame], int(time.time()))
        cl = wave(now)
        out.append(dict(time=t, open=o, high=max(o, cl) + 0.6 + (i * 37 % 11) * 0.03, low=min(o, cl) - 0.6 - (i * 53 % 13) * 0.03, close=cl, tick_volume=5 + i % 9))
    return out


def order_calc_profit(kind, symbol, volume, open_price, close_price):
    return (close_price - open_price) * 100.0 * volume


def order_calc_margin(kind, symbol, volume, price):
    """100 ounces a lot at 1:100."""
    return None if _ctl().get("no_margin") else round(price * 100.0 * volume / 100.0, 2)


def positions_get(ticket=None):
    _load()
    if os.environ.get("FAKE_MOVE"):
        _follow()
    return [p for p in _positions if ticket is None or p.ticket == ticket]


def orders_get(ticket=None):
    _load()
    return [o for o in _orders if ticket is None or o.ticket == ticket]


def history_deals_get(a, b):
    _load()
    return _deals


def _deal(req, entry, profit):
    _next[0] += 1
    _deals.append(NS(ticket=_next[0], position_id=req.get("position", _next[0]), symbol=req["symbol"],
                     type=req["type"], entry=entry, volume=req["volume"], price=req["price"],
                     profit=profit, commission=0.0, swap=0.0, time=int(time.time())))


def _side_ok(kind, price):
    """Buy limits and sell stops wait below the price (2000.0 / 2000.5), the others above it."""
    return price < 2000.25 if kind in (ORDER_TYPE_BUY_LIMIT, ORDER_TYPE_SELL_STOP) else price > 2000.25


def order_check(req):
    return NS(retcode=0 if _side_ok(req["type"], req["price"]) else 10015, comment="Invalid price")


def order_send(req):
    # The broker's round trip.
    time.sleep(int(os.environ.get("FAKE_DELAY_MS", "0")) / 1000.0)
    return _locked(lambda: _order(req))


def _order(req):
    if os.environ.get("FAKE_ALGO", "1") != "1":
        return NS(retcode=10027, comment="client disabled")
    if req["action"] == TRADE_ACTION_SLTP:
        for p in _positions:
            if p.ticket == req["position"]:
                # As the real terminal answers when nothing would change.
                if (p.sl, p.tp) == (req["sl"], req["tp"]):
                    return NS(retcode=10025, comment="No changes")
                if req["sl"] and (req["sl"] > p.price_current if p.type == 0 else req["sl"] < p.price_current):
                    return NS(retcode=10016, comment="Invalid stops")
                p.sl, p.tp = req["sl"], req["tp"]
        return NS(retcode=10009, comment="")
    if req["action"] == TRADE_ACTION_REMOVE:
        _orders[:] = [o for o in _orders if o.ticket != req["order"]]
        return NS(retcode=10009, comment="")
    if req["action"] == TRADE_ACTION_MODIFY:
        o = next(o for o in _orders if o.ticket == req["order"])
        if not _side_ok(o.type, req["price"]):
            return NS(retcode=10015, comment="Invalid price")
        o.price_open, o.sl, o.tp = req["price"], req["sl"], req["tp"]
        return NS(retcode=10009, comment="")
    if req["volume"] > 50:
        return NS(retcode=10014, comment="Invalid volume")
    if req["action"] == TRADE_ACTION_PENDING:
        _next[0] += 1
        _orders.append(NS(ticket=_next[0], symbol=req["symbol"], type=req["type"], volume_current=req["volume"],
                          price_open=req["price"], sl=req.get("sl", 0.0), tp=req.get("tp", 0.0), magic=req["magic"], time_setup=int(time.time())))
        return NS(retcode=10008, comment="")
    if "position" in req:
        p = next(p for p in _positions if p.ticket == req["position"])
        p.volume = round(p.volume - req["volume"], 2)
        if p.volume <= 0:
            _positions.remove(p)
        _deal(req, 1, 1.5)
    else:
        _deal(req, 0, 0.0)
        _positions.append(NS(ticket=_next[0], symbol=req["symbol"], type=req["type"], volume=req["volume"],
                             price_open=req["price"], price_current=req["price"], sl=req.get("sl", 0.0),
                             tp=req.get("tp", 0.0), profit=0.0, swap=0.0, time=int(time.time())))
    return NS(retcode=10009, comment="")


def history_orders_get(position=None):
    return []


def copy_rates_range(symbol, frame, start, end):
    """A made-up wave, the same every time."""
    step = _SECS[frame]
    first, last = int(start.timestamp()) // step * step, int(min(end.timestamp(), time.time() + step))
    out = []
    for k, t in enumerate(range(first, last, step)):
        o = 2000.0 + 3 * math.sin(k / 9) + math.sin(k / 3)
        c = 2000.0 + 3 * math.sin((k + 1) / 9) + math.sin((k + 1) / 3)
        out.append(dict(time=t, open=o, high=max(o, c) + 0.4, low=min(o, c) - 0.4, close=c))
    return out
