"""정산: 토스의 주문·조건 주문 상태를 받아 루시아 몫 장부(`book.py`)에 체결을 반영한다.

언제 부르나: `toss.budget`, 주문·정정·조건 주문의 준비·실행 전, `toss.orders`·`toss.holdings`. 한 번에 한 스레드만 돈다(장부 잠금).

하는 일(항목마다):
- 주문: `GET /api/v1/orders/{orderId}`의 `execution`(filledQuantity·averageFilledPrice·filledAmount·commission·tax)과 `status`를
  본다. **새로 체결된 만큼만** 반영한다(이미 반영한 누적값 acct_*를 빼서). 매수 체결은 보유와 원가(수수료 포함)를 늘리고 그만큼
  예약을 풀며, 루시아 몫 매도 체결은 받은 돈(수수료·세금 뺀)을 실현 손익에 넣고 보유를 평균 단가로 줄인다. 끝난 주문이면
  남은 예약을 풀고 항목을 닫는다.
- 정정으로 바뀐 주문 번호는 실행 단계가 옮겨 둔다. 정산이 옛 번호의 REPLACED를 보면 같은 종목·방향의 미체결 주문이 딱 하나일 때만
  새 번호로 잇고, 아니면 예약을 푼다.
- 결과 모름 주문(번호가 없는 항목): 토스의 주문 응답에는 clientOrderId 칸이 없다. 그래서 미체결·종료 목록에서 종목·방향·호가 유형·
  수량·가격이 같고 접수 시각이 비슷하며 우리가 아직 모르는 주문이 **딱 하나**일 때만 그것이라고 본다. 닮은 주문이 하나도 없고 두 목록이
  완전하며 15분이 지났을 때만 "없다"고 보고 예약을 푼다(시간만으로는 풀지 않는다). 모호하거나 목록이 불완전하면 계속 잡아 둔다.
- 조건 주문: 조건의 `triggeredOrderId`(문서: 일반 주문 API에 그대로 쓸 수 있는 값)가 채워지면 그 주문을 자식 항목으로 만들어 위와
  같이 추적한다(예약·매도 수량은 자식이 이어받는다). 조건 주문이 끝나면(COMPLETED·EXPIRED·찾을 수 없음) 남은 예약을 푼다.
- 어긋남: 실제 보유(`GET /api/v1/holdings`)가 루시아 몫보다 적으면(사용자가 앱에서 팔았다) 60초 뒤에도 그대로일 때 루시아 몫을 줄이고
  없어진 원가를 실현 손실로 넣는다(가용 금액은 그대로). 팔겠다고 낸 주문이 진행 중인 종목은 건너뛴다.
"""

from datetime import datetime, timedelta
from decimal import Decimal

from lucia_addon import AddonError

from . import book as B
from . import util
from .client import TossApiError
from .reserve import FEE_FALLBACK_RATE, reserve_krw
from .util import plain, quote, to_dec

# 주문 상태(openapi.json OrderStatus): PENDING·PENDING_CANCEL·PENDING_REPLACE는 진행 중, FILLED·CANCELED·REJECTED·REPLACED는 끝(CANCELED·
# REJECTED·REPLACED도 filledQuantity가 남을 수 있다). CANCEL_REJECTED·REPLACE_REJECTED는 취소·정정 요청이 거부된 **별도 주문
# 기록**이고 원주문은 이전 상태로 돌아가므로 우리 주문의 상태가 아니다(후보에서 뺀다).
# 미확인: PARTIAL_FILLED는 미체결·종료 두 그룹에 모두 나온다 → 진행 중인지는 미체결 목록에 있는지로 본다.
CHECK_OPEN = ("PARTIAL_FILLED",)
REJECTED_RECORDS = ("CANCEL_REJECTED", "REPLACE_REJECTED")
COND_DONE = ("COMPLETED", "EXPIRED")  # 조건 주문 상태(문서): 최상위에는 CANCELED가 없고, 조건(leg)별로만 CANCELED가 있다
LEG_DONE = ("CANCELED", "EXPIRED", "COMPLETED")
DRIFT_CONFIRM = timedelta(seconds=60)
MATCH_SLACK = timedelta(minutes=5)


def _parse(s):
    try:
        return datetime.fromisoformat(s)
    except (TypeError, ValueError):
        return None


class _Pass:
    """정산 한 번 동안의 캐시(환율·미체결 목록·수수료율)."""

    def __init__(self, svc):
        self.svc = svc
        self.acct = svc.account()
        self._fx = None
        self._open = None
        self._closed = {}
        self._rates = {}

    def fx(self):
        if self._fx is None:
            self._fx = self.svc.fx_rate()
        return self._fx

    def krw(self, native, currency):
        return native * self.fx() if currency == "USD" else native

    def open_orders(self):
        if self._open is None:
            got = self.svc.client.get("/api/v1/orders", "ORDER_HISTORY", params={"status": "OPEN"}, account=self.acct) or {}
            self._open = got.get("orders") or []
        return self._open

    def open_ids(self):
        return {o.get("orderId") for o in self.open_orders()}

    def closed_orders(self, symbol, since):
        """(종료된 주문 목록, 목록이 완전한가). 쪽이 더 있으면(hasNext) 완전하지 않다."""
        key = (symbol, since)
        if key not in self._closed:
            q = {"status": "CLOSED", "symbol": symbol, "from": since, "limit": 100}
            got = self.svc.client.get("/api/v1/orders", "ORDER_HISTORY", params=q, account=self.acct) or {}
            self._closed[key] = (got.get("orders") or [], not got.get("hasNext"))
        return self._closed[key]

    def rate(self, country):
        if country not in self._rates:
            try:
                self._rates[country] = self.svc.commission_rate(country)
            except AddonError as e:
                if e.code in ("ip_not_allowed", "bad_credentials", "token_revoked", "no_credentials"):
                    raise
                self._rates[country] = None
        return self._rates[country]


def _rank(entry):
    if entry["kind"] == "cond":
        return 0
    return 1 if entry["side"] == "BUY" else 2


class Reconciler:
    def __init__(self, svc):
        self.svc = svc

    def reconcile(self):
        """장부를 토스의 현재 상태에 맞춘다. 할 일이 없으면(진행 중인 것도 보유도 없음) 네트워크를 쓰지 않는다."""
        book = self.svc.book
        with book.lock:
            st0 = book.snapshot()
            if not st0["pending"] and not st0["positions"]:
                return
            ps = _Pass(self.svc)
            queue = sorted(st0["pending"], key=lambda k: _rank(st0["pending"][k]))
            seen = set()
            while queue:
                key = queue.pop(0)
                if key in seen:
                    continue
                seen.add(key)
                with book.txn() as st:
                    entry = st["pending"].get(key)
                    if entry is None:
                        continue
                    new = self._cond(st, entry, ps) if entry["kind"] == "cond" else self._order(st, entry, ps)
                queue.extend(new or [])
            with book.txn() as st:
                self._drift(st, ps)

    def final_account(self, st, entry):
        """정정 직후 옛 주문 번호에서 정정 전까지 체결된 것을 마저 센다(실패해도 정정 결과를 막지 않는다)."""
        oid = entry.get("order_id")
        if not oid:
            return
        try:
            ps = _Pass(self.svc)
            o = self.svc.client.get("/api/v1/orders/" + quote(oid), "ORDER_HISTORY", account=ps.acct) or {}
            self._account(st, entry, o, ps)
        except AddonError as e:
            if e.code in ("ip_not_allowed", "bad_credentials", "token_revoked", "no_credentials"):
                raise

    def safe(self):
        """읽기 도구용: 정산이 안 돼도 도구는 답한다. 못 했으면 안내 글을 돌려준다."""
        try:
            self.reconcile()
        except AddonError as e:
            if e.code in ("ip_not_allowed", "bad_credentials", "token_revoked", "no_credentials", "book_unreadable"):
                raise
            return "루시아 몫 정산을 하지 못했다: %s" % e.message[:100]
        return ""

    # ── 주문 ──────────────────────────────────────────────

    def _order(self, st, entry, ps):
        now = self.svc.now()
        oid = entry.get("order_id")
        if not oid:
            return self._find_unknown_order(st, entry, ps)
        try:
            o = self.svc.client.get("/api/v1/orders/" + quote(oid), "ORDER_HISTORY", account=ps.acct)
        except TossApiError as e:
            if e.toss_code == "order-not-found":
                B.release(st, entry, now, "토스에서 주문을 찾지 못했다")
                return []
            raise
        self._settle(st, entry, o or {}, ps)
        return []

    def _settle(self, st, entry, o, ps):
        """주문 상세 하나를 장부에 반영하고, 끝났으면 닫는다."""
        now = self.svc.now()
        self._account(st, entry, o, ps)
        status = o.get("status")
        if status == "REPLACED":
            self._relink(st, entry, ps)
        elif self._terminal(o, ps):
            B.release(st, entry, now, util.STATUS_KO.get(status, status))

    @staticmethod
    def _terminal(o, ps):
        status = o.get("status")
        if o.get("canceledAt") or status in ("FILLED", "CANCELED", "REJECTED"):
            return True
        if status in CHECK_OPEN:
            return o.get("orderId") not in ps.open_ids()
        return False  # PENDING*, 거부 기록(REJECTED_RECORDS), 모르는 상태는 진행 중으로 본다

    def _fees(self, ex, amount, currency, ps):
        """(수수료+세금, 어림 여부). 수수료가 null이면 /commissions의 수율로 어림한다."""
        comm = to_dec(ex.get("commission"))
        tax = to_dec(ex.get("tax"), Decimal(0))
        estimated = False
        if comm is None:
            # 미확인: 체결됐는데 commission이 null일 수 있는지(문서는 nullable). 이때 수수료는 시장 수수료율로 어림하고
            # 세금(국내 매도 증권거래세)은 API에 율이 없어 0으로 둔다. 내역에 '어림'이라고 적는다.
            rate = ps.rate("US" if currency == "USD" else "KR")
            comm = amount * rate if rate else Decimal(0)
            estimated = True
        return comm + tax, estimated

    def _account(self, st, entry, o, ps):
        """새로 체결된 만큼만 반영한다."""
        now = self.svc.now()
        ex = o.get("execution") or {}
        filled = to_dec(ex.get("filledQuantity"), Decimal(0))
        done = B.dec(entry["acct_qty"])
        if filled <= done:
            return
        amount_total = to_dec(ex.get("filledAmount"))
        if amount_total is None:
            avg = to_dec(ex.get("averageFilledPrice"))
            if avg is None:
                return  # 체결 금액을 아직 모른다: 다음에
            amount_total = avg * filled
        currency = o.get("currency") or entry["currency"]
        entry["currency"] = currency
        fees_total, estimated = self._fees(ex, amount_total, currency, ps)
        new_qty = filled - done
        new_amount = amount_total - B.dec(entry["acct_amount"])
        new_fees = fees_total - B.dec(entry["acct_fees"])
        note = " (수수료 어림)" if estimated else ""
        if currency == "USD":
            note += " (환율 %s원/USD)" % util.format_thousands(plain(ps.fx()))
        if entry["side"] == "BUY":
            B.apply_buy_fill(st, entry, new_qty, ps.krw(new_amount + new_fees, currency), now, note)
        else:
            B.apply_sell_fill(st, entry, new_qty, ps.krw(new_amount - new_fees, currency), now, note)
        entry["acct_qty"], entry["acct_amount"], entry["acct_fees"] = plain(filled), plain(amount_total), plain(fees_total)
        if entry["side"] == "BUY":  # 체결한 비율만큼 예약을 푼다
            if entry.get("amount"):
                frac = amount_total / B.dec(entry["amount"], Decimal(1))
            else:
                frac = filled / B.dec(entry["qty"], Decimal(1))
            entry["reserved_krw"] = B.money(max(Decimal(0), B.dec(entry["res_total"]) * (1 - min(frac, Decimal(1)))))

    def _relink(self, st, entry, ps):
        """정정으로 번호가 바뀐 주문: 같은 종목·방향의 미체결 주문이 우리가 모르는 것 하나뿐이면 그것으로 잇는다."""
        now = self.svc.now()
        tracked = {e.get("order_id") for e in st["pending"].values() if e.get("order_id")}
        cands = [o for o in ps.open_orders() if o.get("symbol") == entry["symbol"] and o.get("side") == entry["side"]
                 and o.get("orderId") not in tracked and o.get("status") not in REJECTED_RECORDS]
        if len(cands) != 1:
            B.release(st, entry, now, "정정된 주문의 새 번호를 찾지 못했다")
            return
        self.adopt(st, entry, cands[0], ps, "정정으로 새 주문 번호를 이었다")

    def adopt(self, st, entry, o, ps, why):
        """항목을 이 주문으로 잇는다(체결 기록은 새 번호부터 센다). 예약은 새 주문의 수량·가격으로 다시 잡는다."""
        now = self.svc.now()
        entry["order_id"] = o["orderId"]
        entry["unknown"] = False
        entry["acct_qty"] = entry["acct_amount"] = entry["acct_fees"] = "0"
        # 금액 주문인지는 이 항목(우리가 낸 주문)을 따른다. 응답의 orderAmount로 가리지 않는다: 실제 토스는 국내 지정가 수량 주문에도
        # orderAmount(수량 × 가격)를 채운다(2026-11-27 운영, 사양과 다르다). 그걸로 가리면 수량이 지워져 매도 묶음·예약이 틀어진다.
        if entry.get("amount"):
            entry["amount"] = o.get("orderAmount") or entry["amount"]
        else:
            entry["qty"] = o.get("quantity") or entry.get("qty")
            entry["amount"] = None
        entry["price"] = o.get("price")
        entry["order_type"] = o.get("orderType") or entry["order_type"]
        if entry["side"] == "BUY" and o.get("price") and entry["qty"]:
            # 문서: REPLACED된 원주문은 자기 execution.filledQuantity를 그대로 갖는다. 미확인: 새 주문의 execution이 0부터 시작하는지
            # (여기서는 처음부터 센다. 일부 체결된 루시아 몫 주문의 정정은 준비 단계에서 받지 않는다)
            cur = o.get("currency") or entry["currency"]
            rate = ps.rate("US" if cur == "USD" else "KR")
            res = reserve_krw(B.dec(o["price"]) * B.dec(entry["qty"]), cur, ps.fx() if cur == "USD" else None, False,
                              FEE_FALLBACK_RATE if rate is None else rate)
            entry["res_total"] = entry["reserved_krw"] = B.money(res)
        B.log(st, now, "link", "%s %s: %s(%s)" % (entry["symbol"], entry["side"], why, o["orderId"]), symbol=entry["symbol"])

    @staticmethod
    def _matches(entry, o):
        if o.get("symbol") != entry["symbol"] or o.get("side") != entry["side"] or o.get("orderType") != entry["order_type"]:
            return False
        if o.get("status") in REJECTED_RECORDS:  # 거부된 취소·정정 요청의 기록은 주문이 아니다
            return False
        if entry.get("amount"):
            if B.dec(o.get("orderAmount")) != B.dec(entry["amount"]):
                return False
        elif B.dec(o.get("quantity")) != B.dec(entry.get("qty")):
            return False
        if entry["order_type"] == "LIMIT" and B.dec(o.get("price")) != B.dec(entry.get("price")):
            return False
        at, placed = _parse(o.get("orderedAt")), _parse(entry["placed_at"])
        return at is None or placed is None or at >= placed - MATCH_SLACK

    def _find_unknown_order(self, st, entry, ps):
        now = self.svc.now()
        placed = _parse(entry["placed_at"]) or now
        closed, complete = ps.closed_orders(entry["symbol"], placed.strftime("%Y-%m-%d"))
        cands = list(ps.open_orders()) + list(closed)
        tracked = {e.get("order_id") for e in st["pending"].values() if e.get("order_id")}
        hits = {o["orderId"]: o for o in cands if o.get("orderId") not in tracked and self._matches(entry, o)}
        if len(hits) == 1:
            o = next(iter(hits.values()))
            entry["order_id"], entry["unknown"] = o["orderId"], False
            B.log(st, now, "link", "%s %s: 결과 모름 주문을 찾았다(%s)" % (entry["symbol"], entry["side"], o["orderId"]),
                  symbol=entry["symbol"])
            self._settle(st, entry, o, ps)
        elif not hits and complete and now - placed >= B.UNKNOWN_RULE_OUT:
            # 미체결 목록(전량)과 종료 목록(쪽이 더 없음)에 닮은 주문이 하나도 없다: 주문이 없다고 본다. 목록이 불완전하거나 닮은 주문이
            # 여럿이면(모호) 풀지 않고 예약을 계속 잡아 둔다(자율 실행의 원금 상한이 이 예약에 기대고 있다).
            B.release(st, entry, now, "결과 모름 주문이 없음을 확인해 예약을 풀었다(미체결·종료 목록에 닮은 주문 없음)")
        return []

    # ── 조건 주문 ─────────────────────────────────────────

    def _cond(self, st, entry, ps):
        now = self.svc.now()
        cid = entry.get("cond_id")
        if not cid:
            return self._find_unknown_cond(st, entry, ps)
        try:
            c = self.svc.client.get("/api/v1/conditional-orders/" + quote(cid), "CONDITIONAL_ORDER_HISTORY", account=ps.acct)
        except TossApiError as e:
            if e.toss_code != "conditional-order-not-found":
                raise
            c = None
        new = []
        if c:
            entry["currency"] = "USD" if c.get("market") == "US" else "KRW"
            for name in ("first", "second"):
                leg = c.get(name) or {}
                toid = leg.get("triggeredOrderId")
                if toid and name not in entry["children"] and B.find_by_order_id(st, toid) is None:
                    new.append(self._spawn_child(st, entry, name, leg, toid))
        legs = [c.get(k) for k in ("first", "second") if c and c.get(k)]
        # 미확인: 조건 주문을 취소한 뒤 상세 조회가 무엇을 주는지(문서에 없음). 끝난 상태·찾을 수 없음·모든 조건이 끝남을 끝으로 본다.
        if c is None or c.get("status") in COND_DONE or (legs and all(lg.get("status") in LEG_DONE for lg in legs)):
            B.release(st, entry, now, "조건 주문이 끝났다(%s)" % ("찾을 수 없음" if c is None else util.COND_STATUS_KO.get(c.get("status"))))
        return new

    def _spawn_child(self, st, cond, name, leg, toid):
        now = self.svc.now()
        side = leg.get("orderSide")
        res = cond["reserved_krw"] if side == "BUY" else "0"
        child = B.new_order("t-" + toid, toid, side, cond["symbol"], cond["currency"], cond["qty"], leg.get("orderPrice"),
                            cond["order_type"], None, res, now, parent=cond["key"])
        st["pending"][child["key"]] = child
        cond["children"][name] = toid
        if side == "BUY":
            cond["res_total"] = cond["reserved_krw"] = "0.00"
        else:
            cond["sell_qty"] = "0"  # 이제 자식 주문이 이 수량을 쥔다
        B.log(st, now, "trigger", "조건 주문이 발동해 주문이 생겼다: %s %s %s주(%s)" % (
            cond["symbol"], side, cond["qty"], toid), symbol=cond["symbol"])
        return child["key"]

    def _find_unknown_cond(self, st, entry, ps):
        now = self.svc.now()
        placed = _parse(entry["placed_at"]) or now
        q = {"status": "OPEN", "symbol": entry["symbol"], "limit": 100}
        got = self.svc.client.get("/api/v1/conditional-orders", "CONDITIONAL_ORDER_HISTORY", params=q, account=ps.acct) or {}
        tracked = {e.get("cond_id") for e in st["pending"].values() if e.get("cond_id")}

        def same(c):
            if c.get("conditionalOrderId") in tracked or c.get("type") != entry["ctype"] or c.get("orderType") != entry["order_type"]:
                return False
            if B.dec(c.get("quantity")) != B.dec(entry["qty"]) or c.get("expireDate") != entry["expire"]:
                return False
            for name in ("first", "second"):
                want, have = entry["legs"].get(name), c.get(name)
                if bool(want) != bool(have):
                    return False
                if want and (have.get("orderSide") != want["side"] or B.dec(have.get("triggerPrice")) != B.dec(want["trigger"])
                             or B.dec(have.get("orderPrice")) != B.dec(want.get("price"))):
                    return False
            return True

        hits = [c for c in (got.get("conditionalOrders") or []) if same(c)]
        complete = not got.get("hasNext")
        if len(hits) == 1:
            entry["cond_id"], entry["unknown"] = hits[0]["conditionalOrderId"], False
            B.log(st, now, "link", "%s 조건 주문: 결과 모름 등록을 찾았다(%s)" % (entry["symbol"], entry["cond_id"]), symbol=entry["symbol"])
        elif not hits and complete and now - placed >= B.UNKNOWN_RULE_OUT:
            B.release(st, entry, now, "결과 모름 조건 주문이 없음을 확인해 예약을 풀었다(진행 중 목록에 닮은 조건 주문 없음)")
        return []

    # ── 어긋남 ────────────────────────────────────────────

    def _drift(self, st, ps):
        if not st["positions"]:
            st["drift_seen"] = {}
            return
        now = self.svc.now()
        got = self.svc.client.get("/api/v1/holdings", "ASSET", account=ps.acct) or {}
        items = got.get("items")
        # 보유 목록을 다 받았는지 모르면(꼴이 다르다, 비었다, 다음 쪽이 있다) 몫을 줄이지 않는다. 잘못 줄이면 그 주식을
        # 나중에 팔아도 몫에 돌아오지 않지만, 줄이지 않는 쪽은 가용 금액에 영향이 없다(원가가 그대로 묶여 있다).
        if not isinstance(items, list) or not items or got.get("hasNext"):
            return
        held = {it.get("symbol"): B.dec(it.get("quantity")) for it in items if isinstance(it, dict)}
        seen = st["drift_seen"]
        for sym in list(st["positions"]):
            pos = st["positions"][sym]
            qty = B.dec(pos["qty"])
            have = held.get(sym, Decimal(0))
            if have >= qty or B.pending_sell_qty(st, sym) > 0:
                seen.pop(sym, None)
                continue
            first = _parse(seen.get(sym))
            if first is None:
                seen[sym] = now.isoformat(timespec="seconds")  # 보유 조회가 늦은 것일 수 있어 한 번 더 본다
                continue
            if now - first < DRIFT_CONFIRM:
                continue
            cost = B.dec(pos["cost_krw"])
            lost = cost if have <= 0 else cost * (qty - have) / qty
            st["realized_krw"] = B.money(B.realized(st) - lost)
            pos["qty"], pos["cost_krw"] = plain(have), B.money(cost - lost)
            if have <= 0:
                del st["positions"][sym]
            seen.pop(sym, None)
            B.log(st, now, "drift", "%s 실제 보유(%s주)가 루시아 몫(%s주)보다 적어 몫을 줄였다: 원가 %s원을 실현 손실로 처리(가용 금액은 그대로)" % (
                sym, plain(have), plain(qty), B.money(lost)), symbol=sym)
