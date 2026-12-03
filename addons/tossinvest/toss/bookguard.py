"""루시아 몫(원금 상한)을 돈 동작에 거는 곳: 매수는 가용 금액 안에서만, 매도는 루시아 몫 수량 안에서만 받고, 낸 주문을 장부에 올린다.

- 준비 단계: 정산한 뒤(`fresh`) 가용 금액·몫 수량을 확인하고 카드 줄과 payload의 `book`(lucia|owner)·`book_krw`를 정한다.
- 실행 단계: 같은 확인을 장부 잠금 안에서 다시 하고(카드 여럿을 잇달아 승인해도 원금을 넘지 않게), 전송이 성공하면 예약·진행 중 주문을 적는다.
  결과 모름이면 번호 없는 항목(예약만)을 적고, 정산이 나중에 그 주문을 찾는다.
- `book_krw`는 `est_krw`처럼 카드에 보이지만 토스에는 보내지 않는다: 매수·조건 매수가 장부에 잡을 예약 원화 금액
  (정정은 정정 뒤 전체 금액, 매도는 0).
"""

from decimal import Decimal

from lucia_addon import AddonError

from . import book as B
from .util import fmt_krw, fmt_qty, plain, signed


class BookGuard:
    def __init__(self, svc):
        self.svc = svc

    def principal(self):
        return self.svc.settings.lucia_principal_krw

    def fresh(self):
        """정산하고 장부 상태를 돌려준다."""
        self.svc.reconciler.reconcile()
        return self.svc.book.snapshot()

    # ── 확인 ─────────────────────────────────────────────

    def explain(self, st):
        sm = B.summary(st, self.principal())
        return "원금 %s + 실현 손익 %s − 보유 원가 %s − 예약 %s = 가용 %s" % (
            fmt_krw(sm["principal"]), signed(sm["realized"], "KRW") if sm["realized"] else "0원", fmt_krw(sm["open_cost"]),
            fmt_krw(sm["reserved"]), fmt_krw(sm["available"]))

    def check_buy(self, st, need):
        """매수에 need원(예약)을 쓸 수 있는가. 돌려주는 것은 가용 금액."""
        need = Decimal(need)
        principal = self.principal()
        avail = B.available(st, principal)
        if need <= 0:
            return avail
        if principal <= 0:
            raise AddonError("lucia_budget_zero", "루시아 원금 상한이 0원이라 매수하지 않는다(설정 '루시아 원금 상한'을 올린다)")
        if need > avail:
            raise AddonError("lucia_budget_exceeded", "루시아 가용 금액이 부족하다: %s, 이번 예상 금액 %s" % (self.explain(st), fmt_krw(need)))
        return avail

    @staticmethod
    def buy_line(avail, need, parts=""):
        """need는 예약 금액(예상 금액 + 수수료·여유). parts는 더 잡은 것의 설명."""
        text = "루시아 가용 금액 %s → 주문 뒤 %s" % (fmt_krw(avail), fmt_krw(Decimal(avail) - Decimal(need)))
        return text + (" (예약 %s: %s 포함)" % (fmt_krw(need), parts) if parts else "")

    def unresolved_gate(self, st, auto):
        """결과를 모르는 주문의 예약이 남아 있으면: 카드 없이(auto)는 새 매수를 막고, 아니면 카드로만 가도록 경고 줄을 돌려준다."""
        items = B.unresolved(st)
        if not items:
            return None
        names = ", ".join("%s %s" % (e["symbol"], "조건 주문" if e["kind"] == "cond" else ("매수" if e["side"] == "BUY" else "매도"))
                          for e in items[:3])
        if auto:
            raise AddonError(
                "lucia_unresolved_orders",
                "결과를 모르는 주문 %d건(%s)의 예약이 아직 풀리지 않아 카드 없이는 새로 사지 않는다. toss.orders로 확인하고 정산이 "
                "그 주문을 찾거나 없다고 확인한 뒤에(또는 사용자가 카드로) 다시 청한다" % (len(items), names))
        return "주의: 결과를 모르는 주문 %d건(%s)의 예약이 남아 있다 — 확인될 때까지 매수는 카드로만 한다" % (len(items), names)

    def sell_attribution(self, st, symbol, qty, from_owner, actual_sellable, exclude=None):
        """매도가 루시아 몫인지 내 주식인지 정하고 수량을 확인한다. 돌려주는 것은 (book, 카드 줄)."""
        free = B.lucia_sellable(st, symbol, exclude)
        total = B.lucia_qty(st, symbol)
        if not from_owner:
            if qty > free:
                held = "루시아 몫은 %s주다" % fmt_qty(total)
                busy = total - free
                if busy > 0:
                    held += "(그중 %s주는 이미 매도 주문 중이다)" % fmt_qty(busy)
                raise AddonError("lucia_qty_exceeded", "%s. 원래 가진 주식을 팔려면 from_owner=true로 청한다" % held)
            return "lucia", "루시아 몫 매도: 몫 %s주 중 %s주 · 체결되면 받은 돈(수수료·세금 뺌)이 루시아 가용 금액에 더해진다" % (
                fmt_qty(total), fmt_qty(qty))
        if actual_sellable is not None and qty > actual_sellable - free:
            raise AddonError(
                "owner_qty_exceeded",
                "내 주식은 %s주뿐이다(판매 가능 %s주 가운데 루시아 몫 %s주는 팔 수 없다)" % (
                    fmt_qty(max(Decimal(0), actual_sellable - free)), fmt_qty(actual_sellable), fmt_qty(free)))
        return "owner", "내 주식(루시아 몫 아님) 매도: 받은 돈을 루시아 몫에 더하지 않는다"

    def check_commit(self, spec_kind, p, body, st, auto=False):
        """실행 직전 다시 확인한다(장부 잠금 안, 정산한 상태 st). auto는 카드 없는 실행: 결과 모름 예약이 남았으면 새 매수를 막는다."""
        if spec_kind == "order_place" and p["book"] == "lucia":
            if body["side"] == "BUY":
                if auto:
                    self.unresolved_gate(st, True)
                self.check_buy(st, p["book_krw"])
            elif body.get("quantity"):
                self.sell_attribution(st, body["symbol"], Decimal(body["quantity"]), False, None)
        elif spec_kind == "order_modify":
            entry = B.find_by_order_id(st, self._order_id(p["path"]))
            if entry is None:
                return
            if entry["side"] == "BUY":
                need = max(Decimal(0), p["book_krw"] - B.dec(entry["reserved_krw"]))
                if auto and need > 0:
                    self.unresolved_gate(st, True)
                self.check_buy(st, need)
            elif body.get("quantity"):
                self.sell_attribution(st, entry["symbol"], Decimal(body["quantity"]), False, None, exclude=entry["key"])
        elif spec_kind == "conditional_order_place" and p["book"] == "lucia":
            legs = [body["first"]] + ([body["second"]] if body.get("second") else [])
            if any(lg["orderSide"] == "BUY" for lg in legs):
                if auto:
                    self.unresolved_gate(st, True)
                self.check_buy(st, p["book_krw"])
            if body["type"] in ("SINGLE", "OCO") and body["first"]["orderSide"] == "SELL":
                self.sell_attribution(st, body["symbol"], Decimal(body["quantity"]), False, None)

    @staticmethod
    def _order_id(path):
        from urllib.parse import unquote

        return unquote(path.split("/")[4])

    # ── 장부에 올리기 ────────────────────────────────────

    def record_place(self, body, result, book_krw, unknown=False):
        now = self.svc.now()
        side = body["side"]
        oid = result.get("orderId") if isinstance(result, dict) else None
        res = Decimal(book_krw) if side == "BUY" else Decimal(0)
        entry = B.new_order(body["clientOrderId"], oid, side, body["symbol"], "KRW", body.get("quantity"), body.get("price"),
                            body["orderType"], body.get("orderAmount"), res, now, unknown=unknown or oid is None)
        with self.svc.book.txn() as st:
            st["pending"][entry["key"]] = entry
            size = ("$%s어치" % body["orderAmount"]) if body.get("orderAmount") else "%s주" % body.get("quantity")
            B.log(st, now, "order", "%s 주문%s %s %s%s%s" % (
                "매수" if side == "BUY" else "매도", " 결과 모름(예약만 잡아 둔다)" if entry["unknown"] else " 접수", body["symbol"], size,
                (" @%s" % body["price"]) if body.get("price") else " 시장가",
                (" · 예약 %s원" % B.money(res)) if res > 0 else ""), symbol=body["symbol"])

    def record_modify(self, old_id, new_id, body, book_krw):
        now = self.svc.now()
        with self.svc.book.txn() as st:
            entry = B.find_by_order_id(st, old_id) or B.find_by_order_id(st, new_id)
            if entry is None or entry["order_id"] == new_id:
                return
            self.svc.reconciler.final_account(st, entry)  # 옛 번호에서 정정 전까지 체결된 것을 마저 센다
            entry["order_id"] = new_id
            entry["acct_qty"] = entry["acct_amount"] = entry["acct_fees"] = "0"  # 미확인: 새 번호의 체결 기록은 처음부터 센다
            entry["order_type"] = body["orderType"]
            entry["price"] = body.get("price")
            if body.get("quantity"):
                entry["qty"] = body["quantity"]
            if entry["side"] == "BUY":
                entry["res_total"] = entry["reserved_krw"] = B.money(book_krw)
            B.log(st, now, "modify", "주문 정정 %s %s: 새 주문 번호로 옮겼다%s" % (
                entry["symbol"], entry["side"], (" · 예약 %s원" % B.money(book_krw)) if entry["side"] == "BUY" else ""),
                symbol=entry["symbol"])

    def record_cond(self, body, result, book_krw, unknown=False):
        now = self.svc.now()
        cid = result.get("conditionalOrderId") if isinstance(result, dict) else None
        legs = {}
        for name in ("first", "second"):
            lg = body.get(name)
            legs[name] = ({"side": lg["orderSide"], "trigger": lg["triggerPrice"], "price": lg.get("orderPrice")} if lg else None)
        sell_qty = body["quantity"] if (body["type"] in ("SINGLE", "OCO") and body["first"]["orderSide"] == "SELL") else "0"
        entry = B.new_cond(body["clientOrderId"], cid, body["type"], body["symbol"], "KRW", body["quantity"], body["orderType"],
                           body["expireDate"], legs, Decimal(book_krw), sell_qty, now, unknown=unknown or cid is None)
        with self.svc.book.txn() as st:
            st["pending"][entry["key"]] = entry
            B.log(st, now, "cond", "조건 주문 %s %s %s %s주%s%s" % (
                "결과 모름(예약만 잡아 둔다)" if entry["unknown"] else "등록", body["type"], body["symbol"], body["quantity"],
                (" · 예약 %s원" % B.money(book_krw)) if Decimal(book_krw) > 0 else "",
                (" · 매도 수량 %s주 묶음" % sell_qty) if sell_qty != "0" else ""), symbol=body["symbol"])

    def drop_cond(self, cond_id):
        """조건 주문을 취소했다: 아직 발동하지 않았으면 예약·매도 수량 묶음을 푼다(이미 생긴 주문은 따로 추적된다)."""
        try:
            self.svc.reconciler.reconcile()  # 취소 전에 발동한 조건이 있으면 그 주문을 먼저 따라잡는다
        except AddonError as e:
            if e.code in ("ip_not_allowed", "bad_credentials", "token_revoked", "no_credentials", "book_unreadable"):
                raise
        now = self.svc.now()
        with self.svc.book.txn() as st:
            entry = B.find_cond(st, cond_id)
            if entry is not None:
                B.release(st, entry, now, "조건 주문을 취소했다")

    def lucia_text(self):
        """실행 결과 글에 붙일 한 줄."""
        sm = B.summary(self.svc.book.snapshot(), self.principal())
        return "루시아 가용 금액 %s(예약 반영)" % fmt_krw(sm["available"]), sm
