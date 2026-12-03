"""루시아 몫(원금 상한 장부): 계좌 안에서 루시아가 쓸 수 있는 원금을 체결 기준으로 센다.

    가용 = 원금 상한 + 실현 손익 − 보유 원가(루시아가 산 것) − 예약(아직 체결되지 않은 매수 주문)

- 원금 상한은 설정(`lucia_principal_krw`)이고 호출할 때마다 읽는다. 이 장부는 상한을 모른다(가용을 셀 때 받는다).
- 장부는 데이터 디렉터리의 `lucia_book.json`에 두고, 쓸 때마다 임시 파일 + fsync + os.replace로 바꾼다. 읽을 수 없는
  파일이면 가용을 셀 수 없으므로 돈 동작을 막는다(하루 장부와 같다).
- 이 모듈은 상태와 셈만 한다. 토스에서 체결을 받아 오는 일은 `reconcile.py`가 한다.
- 모든 금액은 원화(KRW) 글이고 소수 둘째 자리까지 둔다. 수량은 plain 글이다. 달러 종목은 체결한 때의 환율로 환산한 값이다.

상태 모양:
    {"version": 1, "realized_krw": "98935.00",
     "positions": {"005930": {"qty": "10", "cost_krw": "500075.00", "currency": "KRW"}},
     "pending": {<키>: <진행 중인 주문 또는 조건 주문>}, "drift_seen": {"005930": <iso>}, "history": [<내역>…]}
"""

import contextlib
import json
import os
import threading
from datetime import timedelta
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP

from lucia_addon import AddonError

from .client import now_kst
from .util import plain

HISTORY_MAX = 200
UNKNOWN_RULE_OUT = timedelta(minutes=15)  # 결과 모름 주문은 이만큼 지난 뒤, 목록이 완전한데도 없을 때만 "없다"고 본다(자동으로 풀지 않는다)
Q2 = Decimal("0.01")


def dec(v, default=Decimal(0)):
    if v is None or v == "":
        return default
    try:
        return Decimal(str(v))
    except (InvalidOperation, ValueError):
        return default


def money(d):
    """원화 글(소수 둘째 자리)."""
    return str(Decimal(d).quantize(Q2, rounding=ROUND_HALF_UP))


def empty_state():
    return {"version": 1, "realized_krw": "0.00", "positions": {}, "pending": {}, "drift_seen": {}, "history": []}


# ── 셈(상태만 본다) ──────────────────────────────────────

def realized(st):
    return dec(st["realized_krw"])


def open_cost(st):
    return sum((dec(p["cost_krw"]) for p in st["positions"].values()), Decimal(0))


def reserved(st):
    return sum((dec(e.get("reserved_krw")) for e in st["pending"].values()), Decimal(0))


def available(st, principal):
    return Decimal(principal) + realized(st) - open_cost(st) - reserved(st)


def lucia_qty(st, symbol):
    pos = st["positions"].get(symbol)
    return dec(pos["qty"]) if pos else Decimal(0)


def pending_sell_qty(st, symbol, exclude=None):
    """루시아가 이미 팔겠다고 내 둔(아직 체결되지 않은) 수량. exclude는 셈에서 뺄 항목 키."""
    total = Decimal(0)
    for key, e in st["pending"].items():
        if key == exclude or e.get("symbol") != symbol:
            continue
        if e["kind"] == "order" and e["side"] == "SELL":
            total += max(Decimal(0), dec(e.get("qty")) - dec(e.get("acct_qty")))
        elif e["kind"] == "cond":
            total += dec(e.get("sell_qty"))
    return total


def lucia_sellable(st, symbol, exclude=None):
    return max(Decimal(0), lucia_qty(st, symbol) - pending_sell_qty(st, symbol, exclude))


def unresolved(st):
    """결과를 모르는 채 예약만 잡아 둔 항목(주문 번호·조건 주문 번호가 아직 없다)."""
    return [e for e in st["pending"].values() if e.get("unknown")]


def find_by_order_id(st, order_id):
    for e in st["pending"].values():
        if e["kind"] == "order" and e.get("order_id") == order_id:
            return e
    return None


def find_cond(st, cond_id):
    for e in st["pending"].values():
        if e["kind"] == "cond" and e.get("cond_id") == cond_id:
            return e
    return None


def log(st, now, kind, text, **extra):
    st["history"].append(dict({"at": now.isoformat(timespec="seconds"), "kind": kind, "text": text}, **extra))
    del st["history"][:-HISTORY_MAX]


def summary(st, principal):
    """원금·실현 손익·보유 원가·예약·가용(모두 Decimal)."""
    return {"principal": Decimal(principal), "realized": realized(st), "open_cost": open_cost(st),
            "reserved": reserved(st), "available": available(st, principal)}


# ── 항목 만들기 ──────────────────────────────────────────

def new_order(key, order_id, side, symbol, currency, qty, price, order_type, amount, res_krw, now, parent=None, unknown=False):
    """진행 중인 주문. res_total은 이 주문 번호에 잡아 둔 예약(매수만), reserved_krw는 남은 예약."""
    return {"kind": "order", "key": key, "order_id": order_id, "unknown": unknown, "side": side, "symbol": symbol,
            "currency": currency, "qty": qty, "price": price, "order_type": order_type, "amount": amount,
            "res_total": money(res_krw), "reserved_krw": money(res_krw), "acct_qty": "0", "acct_amount": "0",
            "acct_fees": "0", "placed_at": now.isoformat(timespec="seconds"), "parent": parent}


def new_cond(key, cond_id, ctype, symbol, currency, qty, order_type, expire, legs, res_krw, sell_qty, now, unknown=False):
    return {"kind": "cond", "key": key, "cond_id": cond_id, "unknown": unknown, "ctype": ctype, "symbol": symbol,
            "currency": currency, "qty": qty, "order_type": order_type, "expire": expire, "legs": legs,
            "res_total": money(res_krw), "reserved_krw": money(res_krw), "sell_qty": sell_qty, "children": {},
            "placed_at": now.isoformat(timespec="seconds")}


# ── 체결 반영 ────────────────────────────────────────────

def apply_buy_fill(st, entry, fill_qty, cost_krw, now, note=""):
    pos = st["positions"].setdefault(entry["symbol"], {"qty": "0", "cost_krw": "0.00", "currency": entry["currency"]})
    pos["qty"] = plain(dec(pos["qty"]) + fill_qty)
    pos["cost_krw"] = money(dec(pos["cost_krw"]) + cost_krw)
    log(st, now, "buy_fill", "매수 체결 %s %s주 · 원가 %s원%s" % (entry["symbol"], plain(fill_qty), money(cost_krw), note),
        symbol=entry["symbol"], qty=plain(fill_qty), krw=money(cost_krw))


def apply_sell_fill(st, entry, fill_qty, proceeds_krw, now, note=""):
    """루시아 몫 매도 체결: 받은 돈(수수료·세금 뺀 것)을 실현 손익에 넣는다. 돌려주는 것은 이번 실현 손익."""
    sym = entry["symbol"]
    pos = st["positions"].get(sym)
    have = dec(pos["qty"]) if pos else Decimal(0)
    covered = min(fill_qty, have)
    if covered <= 0:
        log(st, now, "warn", "%s 매도 체결 %s주가 있지만 루시아 몫이 없어 반영하지 않았다" % (sym, plain(fill_qty)), symbol=sym)
        return Decimal(0)
    proceeds = proceeds_krw * covered / fill_qty  # 루시아 몫을 넘는 수량은 루시아의 돈이 아니다
    cost = dec(pos["cost_krw"])
    cost_sold = cost if covered == have else cost * covered / have
    pnl = proceeds - cost_sold
    st["realized_krw"] = money(realized(st) + pnl)
    pos["qty"] = plain(have - covered)
    pos["cost_krw"] = money(cost - cost_sold)
    if dec(pos["qty"]) <= 0:
        del st["positions"][sym]
    log(st, now, "sell_fill", "매도 체결 %s %s주 · 받은 돈 %s원 · 원가 %s원 · 실현 손익 %s%s원%s" % (
        sym, plain(covered), money(proceeds), money(cost_sold), "+" if pnl > 0 else "", money(pnl), note),
        symbol=sym, qty=plain(covered), krw=money(proceeds), pnl=money(pnl))
    return pnl


def release(st, entry, now, why):
    """항목을 닫는다(남은 예약은 풀린다)."""
    st["pending"].pop(entry["key"], None)
    left = dec(entry.get("reserved_krw"))
    tag = "주문" if entry["kind"] == "order" else "조건 주문"
    log(st, now, "release", "%s 종료(%s %s): %s%s" % (tag, entry.get("symbol"), entry.get("side") or entry.get("ctype"), why,
                                                     (" · 예약 %s원 풀림" % money(left)) if left > 0 else ""),
        symbol=entry.get("symbol"))


class Book:
    """장부 파일 하나. 잠금은 재진입(RLock)이라 정산·실행이 같은 스레드에서 겹쳐 잡아도 된다."""

    def __init__(self, path, now=now_kst):
        self.path = path
        self._now = now
        self.lock = threading.RLock()

    def _load(self):
        try:
            with open(self.path, encoding="utf-8") as f:
                st = json.load(f)
        except FileNotFoundError:
            return empty_state()
        except (OSError, ValueError) as e:
            raise AddonError(
                "book_unreadable",
                "루시아 몫 장부(%s)를 읽지 못해 가용 금액을 셀 수 없다: %s. 파일을 확인한 뒤 고치거나 지워야 한다" % (self.path, e)) from None
        if not isinstance(st, dict) or not all(k in st for k in ("realized_krw", "positions", "pending", "history")):
            raise AddonError("book_unreadable", "루시아 몫 장부(%s)의 모양이 올바르지 않아 가용 금액을 셀 수 없다" % self.path)
        st.setdefault("drift_seen", {})
        return st

    def _save(self, st):
        tmp = self.path + ".tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(st, f, ensure_ascii=False, indent=1)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, self.path)

    def snapshot(self):
        with self.lock:
            return self._load()

    @contextlib.contextmanager
    def txn(self):
        """읽고(st를 고치고) 저장한다. 안에서 오류가 나면 저장하지 않는다."""
        with self.lock:
            st = self._load()
            yield st
            self._save(st)

    def now(self):
        return self._now()
