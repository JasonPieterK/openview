"""A pretend MetaTrader 5 for tests. It never talks to a broker."""

import math
import os
import time
from types import SimpleNamespace as NS

TRADE_ACTION_DEAL, TRADE_ACTION_SLTP = 1, 6
ORDER_TYPE_BUY, ORDER_TYPE_SELL, ORDER_TIME_GTC = 0, 1, 0
ORDER_FILLING_FOK, ORDER_FILLING_IOC, ORDER_FILLING_RETURN = 0, 1, 2
for _n in "M1 M3 M5 M15 M30 H1 H2 H4 H6 H12 D1 W1 MN1".split():
    globals()["TIMEFRAME_" + _n] = _n

_positions, _deals, _next = [], [], [1000]


def initialize():
    return True


def shutdown():
    pass


def last_error():
    return (1, "ok")


def account_info():
    return NS(login=1, server="Demo-Server", currency="USD", leverage=100, balance=10000.0, equity=10000.0,
              margin=0.0, margin_free=10000.0, profit=0.0, trade_mode=0, trade_allowed=True)


def terminal_info():
    return NS(trade_allowed=os.environ.get("FAKE_ALGO", "1") == "1", tradeapi_disabled=False)


def _symbol(name, mode=4):
    return NS(name=name, path="Metals\\" + name, description=name + " test", digits=2, volume_min=0.01,
              volume_max=50.0, volume_step=0.01, trade_mode=mode, filling_mode=2)


def symbols_get():
    return [_symbol("XAUUSD"), _symbol("DEAD", 0)]


def symbol_info(name):
    return _symbol(name)


def symbol_select(name, on):
    return name != "NOPE"


def symbol_info_tick(name):
    return NS(bid=2000.0, ask=2000.5, time=int(time.time()))


def copy_rates_from_pos(symbol, frame, start, count):
    now = int(time.time()) // 60 * 60
    wave = lambda i: 1995.0 + 8.0 * math.sin(i / 23.0) + 3.0 * math.sin(i / 7.0)
    return [dict(time=now - 60 * (count - 1 - i), open=wave(i - 1), high=max(wave(i - 1), wave(i)) + 0.6 + (i * 37 % 11) * 0.03,
                 low=min(wave(i - 1), wave(i)) - 0.6 - (i * 53 % 13) * 0.03, close=wave(i), tick_volume=5 + i % 9) for i in range(count)]


def order_calc_profit(kind, symbol, volume, open_price, close_price):
    return (close_price - open_price) * 100.0 * volume


def positions_get(ticket=None):
    return [p for p in _positions if ticket is None or p.ticket == ticket]


def history_deals_get(a, b):
    return _deals


def _deal(req, entry, profit):
    _next[0] += 1
    _deals.append(NS(ticket=_next[0], position_id=req.get("position", _next[0]), symbol=req["symbol"],
                     type=req["type"], entry=entry, volume=req["volume"], price=req["price"],
                     profit=profit, commission=0.0, swap=0.0, time=int(time.time())))


def order_send(req):
    if os.environ.get("FAKE_ALGO", "1") != "1":
        return NS(retcode=10027, comment="client disabled")
    if req["action"] == TRADE_ACTION_SLTP:
        for p in _positions:
            if p.ticket == req["position"]:
                p.sl, p.tp = req["sl"], req["tp"]
        return NS(retcode=10009, comment="")
    if req["volume"] > 50:
        return NS(retcode=10014, comment="Invalid volume")
    if "position" in req:
        p = positions_get(req["position"])[0]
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
