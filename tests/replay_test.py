"""Run: python3 tests/replay_test.py [style]. Renders replay videos from the pretend terminal."""
import os
import sys
import tempfile
import time
from types import SimpleNamespace as NS

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path[:0] = [os.path.join(ROOT, "mt5"), os.path.join(ROOT, "tests", "fake_mt5")]
import MetaTrader5 as mt5
import openview_replay as replay


def deals(*_):
    now = int(time.time())
    d = lambda p, kind, entry, price, ago, profit: NS(position_id=p, type=kind, entry=entry, price=price, time=now - ago, volume=0.1, profit=profit, commission=-0.7, swap=0.0, symbol="XAUUSD")
    return [d(1, 0, 0, 2000.0, 5400, 0.0), d(1, 1, 1, 2002.5, 3000, 25.0), d(2, 1, 0, 2001.0, 2400, 0.0), d(2, 0, 1, 2002.0, 1200, -10.0),
            d(3, 0, 0, 2000.0, 600, 0.0)]


mt5.history_deals_get = deals

if __name__ == "__main__":
    listed = replay.closed(mt5, 30)
    assert [t["id"] for t in listed] == [2, 1], listed        # newest first; the open one is left out
    assert (listed[1]["side"], listed[1]["profit"]) == ("buy", 25.0)
    out = os.environ.get("REPLAY_OUT") or tempfile.mkdtemp()
    options = dict(style=sys.argv[1] if len(sys.argv) > 1 else "night", length=10, before=15, after=5, ema=[9, 21], title="My gold trade", watermark="@openview",
                   wide="wide" in sys.argv, unit="pips", up="#4CC9F0", down="#FF8A00")
    made = replay.make(mt5, dict(ids=[1], options=options, out=out))
    assert made and os.path.getsize(made[0]) > 100_000, made
    print("ok", made)
    # Two trades joined into one file, and the preview's pictures.
    one = replay.make(mt5, dict(ids=[1, 2], options=dict(options, combine=True, length=6), out=out))
    assert len(one) == 1 and "2_trades" in one[0] and os.path.getsize(one[0]) > 100_000, one
    shots = tempfile.mkdtemp()
    replay.preview(mt5, dict(ids=[1], options=options, out=shots))
    names = sorted(os.listdir(shots))
    assert "thumb_ledger.png" in names and sum(n.startswith("frame") for n in names) >= 30, names
    print("ok", one, shots)
