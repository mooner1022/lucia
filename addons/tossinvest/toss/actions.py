"""토스증권 돈 동작(주문·정정·취소·조건 주문): 준비 → 카드 → 그대로 실행(제안 addons.md 4.10).

- 준비(prepare): 부수 효과 없이 인자를 확인하고 읽기 API로 카드에 보일 것(종목명, 가격 범위, 주문 가능 금액, 예상 금액,
  수수료 추정, 유의 종목)을 모아 `Proposal`을 만든다. 설정 한도(한 건·하루 합계·시장·시장가·고액)를 넘으면 카드를 올리지 않는다.
  payload는 카드에 보이는 그대로 실행될 값이다: {"method", "path", "body", "account", "est_krw"}.
  `est_krw`는 하루 장부용 예상 금액(원)이다. 요청에는 들어가지 않고, 시장가·달러 주문처럼 본문만으로는 원화 금액을
  알 수 없어 카드에 함께 보인다(데몬은 준비 때의 상태를 남기지 않으므로 실행 단계가 이 값으로 한도를 다시 본다).
- 실행(commit): payload로만 보낸다. 주문·조건 주문 생성은 `clientOrderId = 승인 id(36자)`를 넣어 다시 보내도 같은 주문이
  되게 하고, 네트워크 오류·서버 일시 장애에는 같은 본문으로 한 번 다시 보낸다. 정정·취소·조건 주문 취소는 멱등 키가 없어
  다시 보내지 않고 "결과 모름"으로 알린다. 하루 장부는 성공한 뒤에만 적는다.
- `confirmHighValueOrder`는 설정의 "고액 주문 허용"이 켜져 있고 예상 금액이 1억 원에 가까울 때만 true로 넣는다.
"""

import copy
import json
import re
import threading
from datetime import timedelta
from decimal import Decimal

from lucia_addon import AddonError, Proposal, Result

from . import book as B
from . import util
from .bookguard import BookGuard
from .client import TossApiError
from .reserve import FEE_FALLBACK_RATE, parts_text, reserve_krw
from .util import (bad, ceil_int, country_of, fmt_krw, fmt_money, fmt_qty, get_bool, get_date, get_dec, get_str, get_symbol,
                   plain, to_dec)

HIGH_VALUE_KRW = Decimal("100000000")  # 이 금액부터 토스가 확인 플래그를 요구한다(1억 원)
# 미확인: 토스가 시장가·달러 주문의 금액을 어떤 가격·환율로 1억 원과 견주는지는 문서에 없다. 그래서 예상 금액을 이 값으로
# 어림하고, 허용했을 때만 9천만 원부터 플래그를 켠다(시장가·환율 추정 오차 여유). 허용하지 않으면 1억 원부터 거절한다.
CONFIRM_FROM_KRW = Decimal("90000000")
HARD_MAX_KRW = Decimal("3000000000")  # 토스의 최대 주문가능금액(30억 원)
PAYLOAD_PRETTY_MAX = 1200  # 데몬은 1,500자까지 받는다. 여유를 둔다
CARD_LINES_MAX = 12
CARD_TITLE_MAX = 120
OPEN_STATES = ("PENDING", "PARTIAL_FILLED")  # 정정·취소할 수 있는 주문 상태
COND_OPEN_STATES = ("WATCHING", "PAUSED", "ORDERING")
AUTH_FATAL = {"ip_not_allowed", "bad_credentials", "token_revoked", "no_credentials"}
ID_RE = r"[A-Za-z0-9_\-.~%]+"
ORDER_ID_RE = re.compile(r"^[A-Za-z0-9_\-=.~]{1,200}$")


class Spec:
    def __init__(self, kind, method, path_re, group, idempotent, body_keys):
        self.kind = kind
        self.method = method
        self.path_re = re.compile(path_re)
        self.group = group
        self.idempotent = idempotent  # clientOrderId로 다시 보내도 같은 결과가 되는가
        self.body_keys = body_keys  # None이면 본문 없음(DELETE)


SPECS = {
    "toss.order_place": Spec(
        "order_place", "POST", r"^/api/v1/orders$", "ORDER", True,
        {"symbol", "side", "orderType", "quantity", "orderAmount", "price", "timeInForce", "confirmHighValueOrder",
         "clientOrderId"}),
    "toss.order_modify": Spec(
        "order_modify", "POST", r"^/api/v1/orders/%s/modify$" % ID_RE, "ORDER", False,
        {"orderType", "quantity", "price", "confirmHighValueOrder"}),
    "toss.order_cancel": Spec("order_cancel", "POST", r"^/api/v1/orders/%s/cancel$" % ID_RE, "ORDER", False, set()),
    "toss.conditional_order_place": Spec(
        "conditional_order_place", "POST", r"^/api/v1/conditional-orders$", "CONDITIONAL_ORDER", True,
        {"symbol", "type", "quantity", "orderType", "expireDate", "first", "second", "confirmHighValueOrder",
         "clientOrderId"}),
    "toss.conditional_order_cancel": Spec(
        "conditional_order_cancel", "DELETE", r"^/api/v1/conditional-orders/%s$" % ID_RE, "CONDITIONAL_ORDER", False, None),
}


class Actions:
    def __init__(self, svc):
        self.svc = svc
        self.guard = BookGuard(svc)
        # 실행은 한 번에 하나씩: 한도 확인 → 전송 → 장부 기록이 겹치면 카드 둘을 동시에 승인해도 하루 상한을 넘길 수 있다.
        self._commit_lock = threading.Lock()

    # ── 준비 공용 ─────────────────────────────────────────

    def _optional(self, fn):
        """카드에 덧붙일 읽기. 인증 문제가 아니면 실패해도 카드를 막지 않고 None."""
        try:
            return fn()
        except AddonError as e:
            if e.code in AUTH_FATAL:
                raise
            return None

    @staticmethod
    def _autonomous(ctx):
        """이 호출이 카드 없이(사용자가 도구를 자율로 두었다) 도는가."""
        return bool(getattr(ctx, "autonomous", False))

    def _fee_rate(self, country):
        """수수료율(소수 비율). /commissions를 못 받으면 넉넉한 대체 값(FEE_FALLBACK_RATE)을 쓴다. 돌려주는 것은 (율, 받았는가)."""
        rate = self._optional(lambda: self.svc.commission_rate(country))
        return (FEE_FALLBACK_RATE, False) if rate is None else (rate, True)

    def _check_limits(self, est_krw, add_krw, auto=False):
        """설정 한도 확인. 돌려주는 것은 오늘 장부 합계. 넘으면 AddonError. auto는 실행 단계의 재확인용이다: 카드 없이 실행되는
        요청은 고액(1억 원 이상)을 설정과 상관없이 받지 않는다(준비 단계는 고액을 카드로 돌린다)."""
        s = self.svc.settings
        if est_krw >= HARD_MAX_KRW:
            raise AddonError("max_order_amount", "예상 금액 %s이 토스의 최대 주문가능금액(30억 원)을 넘는다" % fmt_krw(est_krw))
        if est_krw >= HIGH_VALUE_KRW and auto:
            raise AddonError(
                "high_value_refused",
                "예상 금액 %s은 1억 원 이상 고액 주문이다. 카드 없이(자율) 도는 주문은 고액 확인 플래그를 쓰지 않아 받지 않는다" % fmt_krw(est_krw))
        if est_krw >= HIGH_VALUE_KRW and not s.allow_high_value:
            raise AddonError(
                "high_value_refused",
                "예상 금액 %s은 1억 원 이상 고액 주문이다. 설정의 '고액 주문 허용'이 꺼져 있어 받지 않는다" % fmt_krw(est_krw))
        if est_krw > s.max_order_krw:
            raise AddonError(
                "limit_exceeded",
                "예상 금액 %s이 한 건 상한 %s을 넘는다(설정 '한 건 상한')" % (fmt_krw(est_krw), fmt_krw(s.max_order_krw)))
        today = self.svc.ledger.total_today()
        if today + add_krw > s.daily_max_krw:
            raise AddonError(
                "daily_limit_exceeded",
                "오늘 누적 %s에 이번 %s을 더하면 하루 상한 %s을 넘는다(설정 '하루 합계 상한')" % (
                    fmt_krw(today), fmt_krw(add_krw), fmt_krw(s.daily_max_krw)))
        return today

    def _to_krw(self, native, currency):
        """(원화 예상 금액(올림 정수), 환율 또는 None)."""
        if currency == "USD":
            fx = self.svc.fx_rate()
            return ceil_int(native * fx), fx
        return ceil_int(native), None

    def _card(self, title, lines, payload, confirm=False):
        """confirm=True면 도구가 자율이어도 데몬이 승인 카드로 돌린다(루시아 몫 밖의 동작·고액 확인 플래그가 든 요청)."""
        text = json.dumps(payload, indent=2, ensure_ascii=False)
        if len(text) > PAYLOAD_PRETTY_MAX:
            raise AddonError("payload_too_large", "실행 내용이 카드에 다 보이기에는 길다(%d자)" % len(text))
        return Proposal(title=title[:CARD_TITLE_MAX], lines=lines[:CARD_LINES_MAX], payload=payload, confirm=confirm)

    def _payload(self, method, path, body, acct, est_krw, book="owner", book_krw=0):
        """카드에 보이고 그대로 실행될 값. est_krw(하루 장부용)·book(lucia|owner)·book_krw(루시아 몫 예약)는 토스에 보내지 않는다."""
        return {"method": method, "path": path, "body": body, "account": str(acct), "est_krw": str(ceil_int(est_krw)),
                "book": book, "book_krw": str(ceil_int(book_krw))}

    def _check_market(self, info):
        """시장 허용·거래 가능 확인. 돌려주는 것은 (국가, 통화)."""
        s = self.svc.settings
        country = country_of(info.get("market"))
        if country is None:
            raise AddonError("unsupported_market", "지원하지 않는 시장(%s)의 종목이다" % info.get("market"))
        if country not in s.markets:
            allowed = ",".join(sorted(s.markets)) or "없음"
            raise AddonError("market_not_allowed", "%s 시장 주문은 설정에서 허용하지 않는다(허용 시장: %s)" % (country, allowed))
        if info.get("status") != "ACTIVE":
            raise AddonError("stock_not_tradable", "상장 상태가 %s라 주문할 수 없다" % info.get("status"))
        if (info.get("koreanMarketDetail") or {}).get("krxTradingSuspended"):
            raise AddonError("trading_suspended", "KRX 거래정지 종목이다")
        return country, info.get("currency")

    def _warning_line(self, symbol):
        got = self._optional(lambda: self.svc.client.get(
            "/api/v1/stocks/%s/warnings" % util.quote(symbol), "STOCK"))
        if got is None:
            return "유의 종목 여부: 확인하지 못했다"
        if not got:
            return None
        parts = []
        for w in got[:4]:
            name = util.WARNING_KO.get(w.get("warningType"), w.get("warningType"))
            where = (w.get("exchange") + " ") if w.get("exchange") else ""
            until = (" ~%s" % w["endDate"]) if w.get("endDate") else ""
            parts.append("%s%s%s" % (where, name, until))
        return "유의: " + ", ".join(parts)

    def _limit_line(self, est_krw, today):
        s = self.svc.settings
        return "한도: 한 건 %s 이하 · 오늘 %s + 이번 %s = %s (하루 상한 %s)" % (
            fmt_krw(s.max_order_krw), fmt_krw(today), fmt_krw(est_krw), fmt_krw(today + est_krw), fmt_krw(s.daily_max_krw))

    def _amount_line(self, native, cur, est_krw, fx, approx):
        if cur == "USD":
            return "예상 금액: %s ≈ %s (환율 %s원/USD 기준 추정)" % (fmt_money(native, cur), fmt_krw(est_krw), util.format_thousands(plain(fx)))
        return "예상 금액: %s%s" % (fmt_krw(native), " (현재가 기준 추정)" if approx else "")

    def _order_id(self, params, key="order_id"):
        oid = get_str(params, key)
        if not ORDER_ID_RE.match(oid):
            raise bad("%s 형식이 올바르지 않다(toss.orders에서 받은 값 그대로)" % key)
        return oid

    # ── 주문 ──────────────────────────────────────────────

    def prepare_place(self, params, ctx=None):
        s = self.svc.settings
        symbol = get_symbol(params)
        side = get_str(params, "side", upper=True, choices=("BUY", "SELL"))
        otype = get_str(params, "order_type", required=False, upper=True, choices=("LIMIT", "MARKET"), default="LIMIT")
        qty = get_dec(params, "quantity", required=False)
        amount = get_dec(params, "order_amount", required=False)
        price = get_dec(params, "price", required=False)
        tif = get_str(params, "time_in_force", required=False, upper=True, choices=("DAY", "CLS", "OPG"), default="DAY")
        from_owner = get_bool(params, "from_owner", False)
        if from_owner and side != "SELL":
            raise bad("from_owner는 매도에만 쓴다(매수는 모두 루시아 몫 원금에서 나간다)")
        if (qty is None) == (amount is None):
            raise bad("quantity(주 수)와 order_amount(달러 금액) 중 정확히 하나를 준다")
        if otype == "LIMIT" and price is None:
            raise bad("지정가 주문은 price가 필요하다(시장가는 order_type을 MARKET으로)")
        if otype == "MARKET" and price is not None:
            raise bad("시장가 주문에는 price를 줄 수 없다")
        if amount is not None and otype != "MARKET":
            raise bad("order_amount(금액 주문)는 시장가(MARKET)만 된다")
        if otype == "MARKET" and not s.allow_market_orders:
            raise AddonError("market_order_not_allowed",
                             "시장가 주문은 설정의 '시장가 주문 허용'이 꺼져 있어 받지 않는다. 지정가로 다시 청한다")

        acct = self.svc.account()
        info = self.svc.stock_info(symbol)
        country, cur = self._check_market(info)
        name = info.get("name")
        label = self.svc.label(symbol, name)

        if amount is not None:
            if country != "US":
                raise bad("order_amount(금액 주문)는 미국 종목만 된다")
        elif qty != qty.to_integral_value():
            if not (country == "US" and otype == "MARKET" and side == "SELL"):
                raise bad("수량은 정수여야 한다(소수점 수량은 미국 시장가 매도만 된다)")
            if qty.as_tuple().exponent < -6:
                raise bad("소수점 수량은 6자리까지 된다")
        if tif == "CLS" and not (country == "US" and otype == "LIMIT"):
            raise bad("time_in_force CLS(장 마감 주문)는 미국 종목 지정가만 된다")
        if tif == "OPG" and country != "KR":
            raise bad("time_in_force OPG(장 개시 주문)는 국내 종목만 된다")

        ref_price = None
        if amount is not None:
            native = amount
        else:
            ref_price = price if otype == "LIMIT" else self.svc.last_price(symbol)[0]
            native = qty * ref_price
        est_krw, fx = self._to_krw(native, cur)
        auto = self._autonomous(ctx)
        today = self._check_limits(est_krw, est_krw)
        # 고액 확인 플래그가 드는 주문은 자율이어도 카드로 간다(아래 _card의 confirm). 카드 없이는 플래그를 쓰지 않는다
        confirm = s.allow_high_value and est_krw >= CONFIRM_FROM_KRW
        rate, rate_got = self._fee_rate(country)
        st = self.guard.fresh()  # 루시아 몫: 정산한 뒤의 장부
        book, book_krw = "owner", Decimal(0)
        buy_line, unresolved_line = None, None
        if side == "BUY":
            unresolved_line = self.guard.unresolved_gate(st, auto)  # 카드 없이는 여기서 거절
            market = otype == "MARKET" and amount is None  # 금액 주문은 금액이 정해져 있어 가격 여유가 필요 없다
            book_krw = reserve_krw(native, cur, fx, market, rate)  # 수수료·환율·시장가 여유를 얹은 예약 금액
            buy_line = self.guard.buy_line(self.guard.check_buy(st, book_krw), book_krw, parts_text(cur, market, rate))
            book = "lucia"

        lines = ["종목: %s · %s" % (label, info.get("market"))]
        if amount is not None:
            what = "%s 시장가 %s어치(금액 주문, 체결 수량은 체결 때 정해진다)" % (util.SIDE_KO[side], fmt_money(amount, cur))
        elif otype == "LIMIT":
            what = "%s 지정가 %s주 × %s" % (util.SIDE_KO[side], fmt_qty(qty), fmt_money(price, cur))
        else:
            what = "%s 시장가 %s주(현재가 %s 기준 추정)" % (util.SIDE_KO[side], fmt_qty(qty), fmt_money(ref_price, cur))
        if tif != "DAY":
            what += " · %s" % tif
        lines.append("주문: " + what)
        lines.append(self._amount_line(native, cur, est_krw, fx, otype == "MARKET" and amount is None))
        lines.append(self._limit_line(est_krw, today))
        if buy_line:
            lines.append(buy_line)
        if unresolved_line:
            lines.append(unresolved_line)

        if otype == "LIMIT" and amount is None:
            lim = self._optional(lambda: self.svc.client.get("/api/v1/price-limits", "MARKET_DATA", params={"symbol": symbol}))
            if lim:
                up, lo = to_dec(lim.get("upperLimitPrice")), to_dec(lim.get("lowerLimitPrice"))
                if (up is not None and price > up) or (lo is not None and price < lo):
                    raise AddonError("price_out_of_range", "지정가 %s이 오늘 가격 범위(하한 %s ~ 상한 %s) 밖이다" % (
                        fmt_money(price, cur), fmt_money(lo, cur) if lo is not None else "-",
                        fmt_money(up, cur) if up is not None else "-"))
                if up is not None or lo is not None:
                    lines.append("가격 범위: 하한 %s ~ 상한 %s" % (fmt_money(lo, cur) if lo is not None else "없음",
                                                               fmt_money(up, cur) if up is not None else "없음"))
        if side == "BUY":
            bp = self.svc.client.get("/api/v1/buying-power", "ORDER_INFO", params={"currency": cur}, account=acct) or {}
            power = to_dec(bp.get("cashBuyingPower"))
            if power is not None:
                if native > power:
                    raise AddonError("insufficient_buying_power", "주문 가능 금액 %s이 예상 금액 %s보다 적다(자동 환전은 없다)" % (
                        fmt_money(power, cur), fmt_money(native, cur)))
                lines.append("주문 가능 금액: %s" % fmt_money(power, cur))
        else:
            sq = self.svc.client.get("/api/v1/sellable-quantity", "ORDER_INFO", params={"symbol": symbol}, account=acct) or {}
            have = to_dec(sq.get("sellableQuantity"))
            if have is not None:
                if qty is not None and qty > have:
                    raise AddonError("insufficient_sellable_quantity", "판매 가능 수량 %s주가 주문 수량 %s주보다 적다" % (
                        fmt_qty(have), fmt_qty(qty)))
                lines.append("판매 가능 수량: %s주" % fmt_qty(have))
            if qty is None and not from_owner:
                raise bad("금액 주문 매도는 루시아 몫 수량을 확인할 수 없어 from_owner=true가 필요하다")
            if qty is not None:
                book, sell_line = self.guard.sell_attribution(st, symbol, qty, from_owner, have)
            else:
                book, sell_line = "owner", "내 주식(루시아 몫 아님) 매도: 받은 돈을 루시아 몫에 더하지 않는다"
            lines.insert(4, sell_line)
        if country == "KR":
            opens = self._optional(lambda: self.svc.client.get(
                "/api/v1/orders", "ORDER_HISTORY", params={"status": "OPEN", "symbol": symbol}, account=acct))
            for o in ((opens or {}).get("orders") or []):
                if o.get("side") != side:
                    raise AddonError("opposite_pending_order_exists",
                                     "같은 종목에 반대 방향 미체결 주문(%s)이 있어 국내 주문은 거부된다. 먼저 취소한다" % o.get("orderId"))
        if rate_got:
            lines.append("수수료 추정: 약 %s (수수료율 %s%%)" % (fmt_money(util.round2(native * rate), cur), plain(rate * 100)))
        warn = self._warning_line(symbol)
        if warn:
            lines.append(warn)
        if otype == "MARKET":
            lines.append("시장가는 승인한 시점의 호가로 체결된다(가격이 움직일 수 있다)")
        if confirm:
            lines.append("고액 주문 확인 플래그(confirmHighValueOrder)를 켠다")

        # 미확인: 호가 단위(tick size)는 로컬에서 확인하지 않는다(맞지 않으면 토스가 400과 올바른 단위를 돌려준다).
        body = {"symbol": symbol, "side": side, "orderType": otype}
        if amount is not None:
            body["orderAmount"] = plain(amount)
        else:
            body["quantity"] = plain(qty)
        if otype == "LIMIT":
            body["price"] = plain(price)
        if tif != "DAY":
            body["timeInForce"] = tif
        if confirm:
            body["confirmHighValueOrder"] = True
        if amount is not None:
            desc = "%s 시장가" % fmt_money(amount, cur)
        elif otype == "LIMIT":
            desc = "%s주 지정가 %s" % (fmt_qty(qty), fmt_money(price, cur))
        else:
            desc = "%s주 시장가" % fmt_qty(qty)
        title = "%s %s %s" % (label, util.SIDE_KO[side], desc)
        # 카드가 꼭 필요한 동작: 루시아 몫 밖(내 주식 매도)·고액 확인 플래그·결과 모름 예약이 남은 매수
        return self._card(title, lines, self._payload("POST", "/api/v1/orders", body, acct, est_krw, book, book_krw),
                          confirm=book == "owner" or bool(confirm) or bool(unresolved_line))

    def _open_order(self, order_id, acct):
        o = self.svc.client.get("/api/v1/orders/" + util.quote(order_id), "ORDER_HISTORY", account=acct) or {}
        if o.get("status") not in OPEN_STATES:
            raise AddonError("order_not_open", "이 주문은 %s 상태라 정정·취소할 수 없다" % util.STATUS_KO.get(o.get("status"), o.get("status")))
        return o

    def _order_native(self, o):
        """주문의 (원래 금액, 통화). 지정가는 수량 × 가격, 금액 주문은 금액. 시장가 수량 주문은 모른다(None).
        수량 × 가격을 먼저 본다: 실제 토스는 국내 지정가에도 orderAmount를 채운다(사양과 다르다, 2026-11-27 운영)."""
        cur = o.get("currency", "KRW")
        qty, price = to_dec(o.get("quantity")), to_dec(o.get("price"))
        if qty is not None and qty > 0 and price is not None:
            return qty * price, cur
        return to_dec(o.get("orderAmount")), cur

    def prepare_modify(self, params, ctx=None):
        s = self.svc.settings
        order_id = self._order_id(params)
        acct = self.svc.account()
        o = self._open_order(order_id, acct)
        info = self.svc.stock_info(o["symbol"])
        country, cur = self._check_market(info)
        otype = get_str(params, "order_type", required=False, upper=True, choices=("LIMIT", "MARKET"), default=o.get("orderType"))
        qty = get_dec(params, "quantity", required=False)
        price = get_dec(params, "price", required=False)
        if otype == "MARKET":
            if price is not None:
                raise bad("시장가로 정정할 때는 price를 줄 수 없다")
            if not s.allow_market_orders:
                raise AddonError("market_order_not_allowed", "시장가 주문은 설정의 '시장가 주문 허용'이 꺼져 있어 받지 않는다")
        elif price is None:
            price = to_dec(o.get("price"))
            if price is None:
                raise bad("지정가로 정정하려면 price가 필요하다")
        if country == "US":
            if qty is not None:
                raise bad("미국 주문은 정정에서 수량을 바꿀 수 없다(가격만 바꾼다). 수량을 바꾸려면 취소하고 새로 낸다")
        else:
            if qty is None:
                if o.get("status") == "PARTIAL_FILLED":
                    raise bad("일부 체결된 국내 주문은 정정 quantity를 직접 줘야 한다")  # 미확인: 정정 quantity가 전체 수량인지 잔량인지
                qty = to_dec(o.get("quantity"))
            if qty is None or qty != qty.to_integral_value() or qty <= 0:
                raise bad("국내 주문 정정 수량은 양의 정수여야 한다")
        base_qty = qty if qty is not None else to_dec(o.get("quantity"))
        ref = price if otype == "LIMIT" else self.svc.last_price(o["symbol"])[0]
        native = base_qty * ref
        est_krw, fx = self._to_krw(native, cur)
        old_native, _ = self._order_native(o)
        old_krw = self._to_krw(old_native, cur)[0] if old_native is not None else Decimal(0)
        add = max(Decimal(0), est_krw - old_krw)  # 하루 장부에는 늘어난 만큼만 더한다
        auto = self._autonomous(ctx)
        today = self._check_limits(est_krw, add)
        confirm = s.allow_high_value and est_krw >= CONFIRM_FROM_KRW  # 고액 확인 플래그가 들면 자율이어도 카드로

        # 루시아 몫: 루시아가 낸 주문(장부에 있는 것)이면 예약·수량을 장부에서 확인하고, 아니면 내 주문이다.
        st = self.guard.fresh()
        entry = B.find_by_order_id(st, order_id)
        if entry is not None and B.dec(entry["acct_qty"]) > 0:
            # 일부 체결된 루시아 몫 주문: 정정하면 새 주문 번호의 체결 기록·수량이 어떻게 이어지는지 문서에 없어 장부가 어긋날 수 있다
            raise AddonError("lucia_partial_modify", "일부 체결된 루시아 몫 주문(%s주 체결)은 정정하지 않는다. 취소하고 새로 낸다" % fmt_qty(entry["acct_qty"]))
        book, book_krw, book_line, unresolved_line = "owner", Decimal(0), None, None
        if o.get("side") == "BUY":
            if entry is None:
                if add > 0:
                    raise AddonError("lucia_untracked_buy", "이 매수 주문은 루시아가 낸 것이 아니라 금액을 늘릴 수 없다. 취소하고 새로 낸다")
            else:
                rate, _ = self._fee_rate(country)
                market = otype == "MARKET"
                new_res = reserve_krw(native, cur, fx, market, rate)  # 정정 뒤 예약(수수료·여유 포함)
                need = max(Decimal(0), new_res - B.dec(entry["reserved_krw"]))
                if need > 0:
                    unresolved_line = self.guard.unresolved_gate(st, auto)
                avail = self.guard.check_buy(st, need)
                book, book_krw = "lucia", new_res
                book_line = "루시아 가용 금액 %s → 정정 뒤 %s(예약 %s → %s: %s 포함)" % (
                    fmt_krw(avail), fmt_krw(avail - need), fmt_krw(entry["reserved_krw"]), fmt_krw(new_res),
                    parts_text(cur, market, rate))
        elif entry is not None:
            _, book_line = self.guard.sell_attribution(st, o["symbol"], base_qty, False, None, exclude=entry["key"])
            book = "lucia"
        elif base_qty > to_dec(o.get("quantity"), Decimal(0)):  # 수량을 늘리는 내 주식 매도: 루시아 몫을 침범하지 않게
            sq = self.svc.client.get("/api/v1/sellable-quantity", "ORDER_INFO", params={"symbol": o["symbol"]}, account=acct) or {}
            _, book_line = self.guard.sell_attribution(st, o["symbol"], base_qty - to_dec(o.get("quantity"), Decimal(0)), True,
                                                       to_dec(sq.get("sellableQuantity")))

        label = self.svc.label(o["symbol"], info.get("name"))
        lines = ["종목: %s · %s" % (label, info.get("market")),
                 "원 주문: %s %s %s주%s · %s" % (
                     util.SIDE_KO.get(o.get("side")), util.TYPE_KO.get(o.get("orderType")), fmt_qty(o.get("quantity")),
                     (" × " + fmt_money(o["price"], cur)) if o.get("price") else "",
                     util.STATUS_KO.get(o.get("status")))]
        new = "정정: %s" % util.TYPE_KO[otype]
        if otype == "LIMIT":
            new += " 가격 %s" % fmt_money(price, cur)
        if country == "KR":
            new += " 수량 %s주" % fmt_qty(qty)
        lines.append(new)
        lines.append(self._amount_line(native, cur, est_krw, fx, otype == "MARKET"))
        lines.append("한도: 한 건 %s 이하 · 늘어나는 금액 %s → 오늘 %s (하루 상한 %s)" % (
            fmt_krw(s.max_order_krw), fmt_krw(add), fmt_krw(today + add), fmt_krw(s.daily_max_krw)))
        if book_line:
            lines.append(book_line)
        if unresolved_line:
            lines.append(unresolved_line)
        if otype == "LIMIT":
            lim = self._optional(lambda: self.svc.client.get("/api/v1/price-limits", "MARKET_DATA", params={"symbol": o["symbol"]}))
            if lim:
                up, lo = to_dec(lim.get("upperLimitPrice")), to_dec(lim.get("lowerLimitPrice"))
                if (up is not None and price > up) or (lo is not None and price < lo):
                    raise AddonError("price_out_of_range", "지정가 %s이 오늘 가격 범위 밖이다" % fmt_money(price, cur))
        lines.append("정정하면 새 주문 번호가 발급되고 이전 번호는 쓸 수 없다")
        if confirm:
            lines.append("고액 주문 확인 플래그(confirmHighValueOrder)를 켠다")
        body = {"orderType": otype}
        if country == "KR":
            body["quantity"] = plain(qty)
        if otype == "LIMIT":
            body["price"] = plain(price)
        if confirm:
            body["confirmHighValueOrder"] = True
        path = "/api/v1/orders/%s/modify" % util.quote(order_id)
        return self._card("%s 주문 정정 → %s" % (label, new[4:]), lines, self._payload("POST", path, body, acct, add, book, book_krw),
                          confirm=book == "owner" or bool(confirm) or bool(unresolved_line))

    def prepare_cancel(self, params, ctx=None):
        order_id = self._order_id(params)
        acct = self.svc.account()
        o = self._open_order(order_id, acct)
        cur = o.get("currency", "KRW")
        label = self.svc.label(o.get("symbol", "?"))
        ex = o.get("execution") or {}
        lines = ["종목: %s" % label,
                 "취소할 주문: %s %s %s주%s · %s" % (
                     util.SIDE_KO.get(o.get("side")), util.TYPE_KO.get(o.get("orderType")), fmt_qty(o.get("quantity")),
                     (" × " + fmt_money(o["price"], cur)) if o.get("price") else "", util.STATUS_KO.get(o.get("status"))),
                 "체결된 수량: %s주 (체결된 것은 취소되지 않는다)" % fmt_qty(ex.get("filledQuantity")),
                 "접수 시각: %s" % util.kst_text(o.get("orderedAt"))]
        mine = B.find_by_order_id(self.svc.book.snapshot(), order_id) is not None  # 취소는 정산 없이 장부만 본다
        lines.append("루시아 몫 주문: 취소되면 예약·매도 수량 묶음이 풀린다" if mine else "내 주문(루시아 몫 아님)")
        path = "/api/v1/orders/%s/cancel" % util.quote(order_id)
        return self._card("%s 주문 취소" % label, lines, self._payload("POST", path, {}, acct, 0, "lucia" if mine else "owner", 0),
                          confirm=not mine)  # 루시아가 낸 주문이 아니면(내 주문) 카드로

    # ── 조건 주문 ─────────────────────────────────────────

    def _leg(self, raw, name, otype):
        if not isinstance(raw, dict):
            raise bad("%s는 {side, trigger_price, order_price} 객체여야 한다" % name)
        side = get_str(raw, "side", upper=True, choices=("BUY", "SELL"))
        trig = get_dec(raw, "trigger_price")
        op = get_dec(raw, "order_price", required=(otype == "LIMIT"))
        if otype == "MARKET" and op is not None:
            raise bad("시장가 조건 주문에는 %s.order_price를 줄 수 없다" % name)
        return {"side": side, "trigger": trig, "order_price": op}

    def prepare_conditional_place(self, params, ctx=None):
        s = self.svc.settings
        symbol = get_symbol(params)
        ctype = get_str(params, "type", required=False, upper=True, choices=("SINGLE", "OCO", "OTO"), default="SINGLE")
        qty = get_dec(params, "quantity")
        otype = get_str(params, "order_type", required=False, upper=True, choices=("LIMIT", "MARKET"), default="LIMIT")
        expire = get_date(params, "expire_date", required=True)
        from_owner = get_bool(params, "from_owner", False)
        first = self._leg(params.get("first"), "first", otype)
        second = None
        if ctype == "SINGLE":
            if params.get("second"):
                raise bad("SINGLE 조건 주문에는 second를 줄 수 없다")
        else:
            second = self._leg(params.get("second"), "second", otype)
            if otype != "LIMIT":
                raise bad("OCO·OTO 조건 주문은 지정가(LIMIT)만 된다")
            if ctype == "OCO" and not (first["side"] == "SELL" and second["side"] == "SELL"):
                raise bad("OCO는 first·second 모두 SELL이어야 한다")
            if ctype == "OTO" and not (first["side"] == "BUY" and second["side"] == "SELL"):
                raise bad("OTO는 first가 BUY, second가 SELL이어야 한다")
        if from_owner and not (ctype in ("SINGLE", "OCO") and first["side"] == "SELL"):
            raise bad("from_owner는 SINGLE 매도와 OCO에만 쓴다(매수와 OTO는 루시아 몫 원금에서 나간다)")
        if qty != qty.to_integral_value():
            raise bad("조건 주문 수량은 정수여야 한다")  # 미확인: 조건 주문의 소수점 수량 허용 여부
        if otype == "MARKET" and not s.allow_market_orders:
            raise AddonError("market_order_not_allowed", "시장가 조건 주문은 설정의 '시장가 주문 허용'이 꺼져 있어 받지 않는다")
        today_kst = self.svc.now().date()
        if expire < today_kst or expire > today_kst + timedelta(days=365):
            raise bad("expire_date는 오늘(%s)부터 1년 안이어야 한다" % today_kst.isoformat())

        acct = self.svc.account()
        info = self.svc.stock_info(symbol)
        country, cur = self._check_market(info)
        label = self.svc.label(symbol, info.get("name"))
        now_price = None
        if ctype == "OCO":
            now_price = self.svc.last_price(symbol)[0]
            if not (first["trigger"] > now_price > second["trigger"]):
                raise bad("OCO는 first 감시가 > 현재가(%s) > second 감시가여야 한다" % fmt_money(now_price, cur))
        legs = [first] + ([second] if second else [])
        native = max(qty * (lg["order_price"] if lg["order_price"] is not None else lg["trigger"]) for lg in legs)
        est_krw, fx = self._to_krw(native, cur)
        auto = self._autonomous(ctx)
        today = self._check_limits(est_krw, est_krw)  # 조건 주문은 등록할 때 센다(발동 여부와 무관, 취소해도 돌려주지 않는다)
        confirm = s.allow_high_value and est_krw >= CONFIRM_FROM_KRW  # 고액 확인 플래그가 들면 자율이어도 카드로

        # 루시아 몫: 매수 조건은 원금에서 예약(발동할 때까지 묶는다), 매도 조건은 루시아 몫 수량 안에서만(내 주식은 from_owner)
        st = self.guard.fresh()
        buy_native = max((qty * (lg["order_price"] if lg["order_price"] is not None else lg["trigger"])
                          for lg in legs if lg["side"] == "BUY"), default=Decimal(0))
        buy_krw, unresolved_line = Decimal(0), None
        book, book_line = "lucia", None
        if buy_native > 0:
            rate, _ = self._fee_rate(country)
            market = otype == "MARKET"  # 시장가 조건은 감시가로 어림하므로 시장가 여유를 얹는다
            buy_krw = reserve_krw(buy_native, cur, fx, market, rate)  # 수수료·환율·시장가 여유를 얹은 예약 금액
            unresolved_line = self.guard.unresolved_gate(st, auto)
            book_line = self.guard.buy_line(self.guard.check_buy(st, buy_krw), buy_krw, parts_text(cur, market, rate))
        if ctype in ("SINGLE", "OCO") and first["side"] == "SELL":
            actual = None
            if from_owner:
                sq = self.svc.client.get("/api/v1/sellable-quantity", "ORDER_INFO", params={"symbol": symbol}, account=acct) or {}
                actual = to_dec(sq.get("sellableQuantity"))
            book, book_line = self.guard.sell_attribution(st, symbol, qty, from_owner, actual)

        lines = ["종목: %s · %s" % (label, info.get("market")),
                 "%s 조건 주문: %s주 · %s · 만료 %s" % (ctype, fmt_qty(qty), util.TYPE_KO[otype], expire.isoformat())]
        for n, lg in (("1", first), ("2", second)):
            if lg:
                piece = "조건%s: 가격이 %s에 닿으면 %s" % (n, fmt_money(lg["trigger"], cur), util.SIDE_KO[lg["side"]])
                piece += (" 주문가 %s" % fmt_money(lg["order_price"], cur)) if lg["order_price"] is not None else " (시장가)"
                lines.append(piece)
        cp = now_price if now_price is not None else self._optional(lambda: self.svc.last_price(symbol)[0])
        if cp is not None:
            lines.append("현재가: %s" % fmt_money(cp, cur))
        lines.append(self._amount_line(native, cur, est_krw, fx, otype == "MARKET").replace("예상 금액", "예상 금액(한 조건 기준)"))
        lines.append(self._limit_line(est_krw, today))
        if book_line:
            lines.append(book_line)
        if unresolved_line:
            lines.append(unresolved_line)
        lines.append("발동하면 사람 확인 없이 주문이 나간다. 국내는 KRX 정규장에서만, 미국은 거래 가능한 모든 시간대에 발동한다")
        warn = self._warning_line(symbol)
        if warn:
            lines.append(warn)
        if confirm:
            lines.append("고액 주문 확인 플래그(confirmHighValueOrder)를 켠다")

        def leg_body(lg):
            b = {"orderSide": lg["side"], "triggerPrice": plain(lg["trigger"])}
            if lg["order_price"] is not None:
                b["orderPrice"] = plain(lg["order_price"])
            return b

        body = {"symbol": symbol, "type": ctype, "quantity": plain(qty), "orderType": otype,
                "expireDate": expire.isoformat(), "first": leg_body(first)}
        if second:
            body["second"] = leg_body(second)
        if confirm:
            body["confirmHighValueOrder"] = True
        title = "%s %s 조건 주문 %s주(만료 %s)" % (label, ctype, fmt_qty(qty), expire.isoformat())
        return self._card(title, lines, self._payload("POST", "/api/v1/conditional-orders", body, acct, est_krw, book, buy_krw),
                          confirm=book == "owner" or bool(confirm) or bool(unresolved_line))

    def prepare_conditional_cancel(self, params, ctx=None):
        cid = get_str(params, "conditional_order_id")
        if not ORDER_ID_RE.match(cid):
            raise bad("conditional_order_id 형식이 올바르지 않다(toss.conditional_orders에서 받은 값 그대로)")
        acct = self.svc.account()
        c = self.svc.client.get("/api/v1/conditional-orders/" + util.quote(cid), "CONDITIONAL_ORDER_HISTORY", account=acct) or {}
        if c.get("status") not in COND_OPEN_STATES + ("ORDERED",):
            raise AddonError("order_not_open", "이 조건 주문은 %s 상태라 취소할 수 없다" % util.COND_STATUS_KO.get(c.get("status"), c.get("status")))
        label = self.svc.label(c.get("symbol", "?"))
        lines = ["종목: %s" % label, "취소할 조건 주문: %s" % self.svc.cond_line(c)[:190]]
        mine = B.find_cond(self.svc.book.snapshot(), cid) is not None
        lines.append("루시아 몫 조건 주문: 취소되면 예약·매도 수량 묶음이 풀린다" if mine else "내 조건 주문(루시아 몫 아님)")
        path = "/api/v1/conditional-orders/%s" % util.quote(cid)
        return self._card("%s 조건 주문 취소" % label, lines, self._payload("DELETE", path, None, acct, 0, "lucia" if mine else "owner", 0),
                          confirm=not mine)  # 루시아가 건 조건 주문이 아니면 카드로

    # ── 실행 ──────────────────────────────────────────────

    def _check_payload(self, spec, payload):
        """카드에서 돌아온 payload가 이 도구의 것이 맞는지 확인한다(엉뚱한 경로로 보내지 않게)."""
        if not isinstance(payload, dict):
            raise AddonError("bad_payload", "실행 내용(payload)이 객체가 아니다")
        path, account = payload.get("path"), payload.get("account")
        if payload.get("method") != spec.method or not isinstance(path, str) or not spec.path_re.match(path):
            raise AddonError("bad_payload", "이 도구가 보낼 수 없는 요청이다: %s %s" % (payload.get("method"), path))
        if not isinstance(account, str) or not account.isdigit():
            raise AddonError("bad_payload", "계좌(account) 값이 올바르지 않다")
        est_text = str(payload.get("est_krw", "0"))
        if not util.DEC_RE.match(est_text):
            raise AddonError("bad_payload", "est_krw 값이 올바르지 않다")
        body = payload.get("body")
        if spec.body_keys is None:
            if body is not None:
                raise AddonError("bad_payload", "이 요청에는 본문이 없어야 한다")
        else:
            if not isinstance(body, dict) or not set(body) <= spec.body_keys:
                raise AddonError("bad_payload", "본문에 허용하지 않는 칸이 있다")
        book, book_krw = payload.get("book"), str(payload.get("book_krw", "0"))
        if book not in ("lucia", "owner") or not util.DEC_RE.match(book_krw):
            raise AddonError("bad_payload", "루시아 몫 표시(book·book_krw)가 올바르지 않다")
        # 매수는 모두 루시아 몫 원금에서 나간다: 내 몫(owner)으로 표시된 매수는 실행하지 않는다
        if isinstance(body, dict) and book != "lucia" and (
                body.get("side") == "BUY" or any(isinstance(body.get(k), dict) and body[k].get("orderSide") == "BUY"
                                                  for k in ("first", "second"))):
            raise AddonError("bad_payload", "매수 요청은 루시아 몫(book=lucia)이어야 한다")
        return {"path": path, "account": account, "body": body, "est": Decimal(est_text), "book": book,
                "book_krw": Decimal(book_krw)}

    @staticmethod
    def _client_order_id(ctx):
        raw = getattr(ctx, "action", None)
        cid = re.sub(r"[^A-Za-z0-9_\-]", "", str(raw or ""))[:36]
        if not cid:
            raise AddonError("no_action_id", "승인 id가 없어 중복 주문을 막을 수 없다. 실행하지 않는다")
        return cid

    def _send(self, spec, p, body, cid):
        client, svc = self.svc.client, self.svc
        resent = polls = 0
        while True:
            try:
                return client.request(spec.method, p["path"], group=spec.group, body=body, account=p["account"])
            except AddonError as e:
                transient = e.code == "network" or (isinstance(e, TossApiError) and e.transient)
                if spec.idempotent:
                    if isinstance(e, TossApiError) and e.toss_code == "request-in-progress":
                        if polls < 3:
                            polls += 1
                            svc.sleep(1.0)  # 처음 요청이 아직 처리 중: 같은 본문으로 다시 물으면 처음 결과를 돌려준다
                            continue
                        raise AddonError("unknown_result", self._unknown_text(spec, cid, e)) from None  # 곧 접수될 수 있다
                    if transient and not resent:
                        resent = True
                        svc.sleep(0.5)
                        continue
                if transient:
                    raise AddonError("unknown_result", self._unknown_text(spec, cid, e)) from None
                raise

    @staticmethod
    def _unknown_text(spec, cid, err):
        base = "요청이 접수됐는지 알 수 없다(%s). 더 보내지 않았다. " % err.message[:100]
        if spec.kind == "order_place":
            return base + "toss.orders(status=OPEN)로 주문이 접수됐는지 먼저 확인한다(clientOrderId %s)" % cid
        if spec.kind == "conditional_order_place":
            return base + "toss.conditional_orders로 등록됐는지 먼저 확인한다(clientOrderId %s)" % cid
        if spec.kind == "order_modify":
            return base + "toss.orders로 정정됐는지 확인한다(정정되면 주문 번호가 바뀐다)"
        return base + "toss.orders·toss.conditional_orders로 상태를 확인한다"

    def commit(self, tool, payload, ctx):
        spec = SPECS.get(tool)
        if spec is None:
            raise AddonError("unknown_tool", "돈 동작 도구가 아니다: %s" % tool)
        p = self._check_payload(spec, payload)
        action = str(getattr(ctx, "action", "") or "")
        if not action:
            raise AddonError("no_action_id", "승인 id가 없어 실행하지 않는다")
        with self._commit_lock:
            return self._commit_locked(spec, p, action, ctx)

    def _commit_locked(self, spec, p, action, ctx):
        prior = self.svc.ledger.find(action)
        if prior:  # 같은 승인을 다시 실행하라고 해도 두 번 보내지 않는다
            return Result(text="이미 실행한 승인이다(결과 id %s). 다시 보내지 않았다" % prior.get("result_id"),
                          data={"duplicate": True, "result_id": prior.get("result_id")})
        auto = self._autonomous(ctx)
        if auto:  # 카드 없이 실행되는 호출은 루시아 몫 안의 동작만, 고액 확인 플래그 없이만
            if p["book"] != "lucia":
                raise AddonError("autonomous_out_of_book", "루시아 몫 밖의 동작(내 주식·내 주문)은 카드 없이 실행하지 않는다. 카드로 청한다")
            if isinstance(p["body"], dict) and p["body"].get("confirmHighValueOrder"):
                raise AddonError("high_value_refused", "고액 주문 확인 플래그가 든 요청은 카드 없이 실행하지 않는다")
        if p["est"] > 0:
            self._check_limits(p["est"], p["est"], auto)  # 카드를 여럿 올려 둔 뒤 잇달아 승인해도 한도를 넘지 않게 다시 본다
        if isinstance(p["body"], dict) and p["body"].get("confirmHighValueOrder") and not self.svc.settings.allow_high_value:
            # 카드를 올린 뒤 '고액 주문 허용'을 껐다. 정정은 est_krw가 늘어난 금액뿐이라 위의 확인으로는 걸리지 않는다
            raise AddonError("high_value_refused", "고액 주문 확인 플래그가 든 요청인데 설정의 '고액 주문 허용'이 꺼져 있어 실행하지 않는다")
        body = copy.deepcopy(p["body"]) if spec.body_keys is not None else None
        cid = None
        if spec.idempotent:
            cid = self._client_order_id(ctx)
            body["clientOrderId"] = cid
        guard, tracked = self.guard, spec.kind not in ("order_cancel", "conditional_order_cancel")
        with self.svc.book.lock:  # 정산 → 원금 확인 → 전송 → 장부 기록을 한 덩이로(카드를 잇달아 승인해도 원금을 넘지 않게)
            if tracked:
                guard.check_commit(spec.kind, p, body, guard.fresh(), auto)
            try:
                result = self._send(spec, p, body, cid)
            except AddonError as e:
                if e.code == "unknown_result":
                    self._book_unknown(spec, p, body)
                raise
            result_id = None
            if isinstance(result, dict):
                result_id = result.get("orderId") or result.get("conditionalOrderId")
            lucia_note, lucia = self._book_success(spec, p, body, result)
        note = ""
        symbol = body.get("symbol") if isinstance(body, dict) else None
        try:
            self.svc.ledger.record(action, spec.kind, symbol, p["est"], result_id)
        except (AddonError, OSError) as e:
            note = " (하루 장부에 적지 못했다: %s)" % getattr(e, "message", e)
        text, data = self._describe(spec, p, body, result, result_id)
        if lucia:
            data["lucia"] = lucia
        return Result(text=text + lucia_note + note, data=data)

    def _book_unknown(self, spec, p, body):
        """결과 모름: 루시아 몫 주문이면 예약만 번호 없이 잡아 둔다(정산이 나중에 그 주문을 찾거나, 완전한 목록에 없음을 확인할 때까지 계속 잡아 둔다)."""
        try:
            if spec.kind == "order_place" and p["book"] == "lucia":
                self.guard.record_place(body, None, p["book_krw"], unknown=True)
            elif spec.kind == "conditional_order_place" and p["book"] == "lucia":
                self.guard.record_cond(body, None, p["book_krw"], unknown=True)
        except (AddonError, OSError):
            pass  # 원래 오류(unknown_result)를 그대로 알린다

    def _book_success(self, spec, p, body, result):
        """성공한 요청을 루시아 몫 장부에 올린다. 돌려주는 것은 (결과 글에 붙일 말, data용 요약)."""
        k = spec.kind
        try:
            if k == "order_place" and p["book"] == "lucia":
                self.guard.record_place(body, result, p["book_krw"])
            elif k == "order_modify":
                self.guard.record_modify(self.guard._order_id(p["path"]), result.get("orderId"), body, p["book_krw"])
            elif k == "conditional_order_place" and p["book"] == "lucia":
                self.guard.record_cond(body, result, p["book_krw"])
            elif k == "conditional_order_cancel":
                from urllib.parse import unquote

                self.guard.drop_cond(unquote(p["path"].rsplit("/", 1)[1]))
            try:
                self.svc.reconciler.reconcile()  # 곧바로 체결됐을 수 있다(실패해도 접수 결과는 그대로)
            except AddonError:
                pass
            if p["book"] == "lucia" and k != "order_cancel":
                text, sm = self.guard.lucia_text()
                return " · " + text, {"available_krw": B.money(sm["available"]), "reserved_krw": B.money(sm["reserved"]),
                                      "realized_krw": B.money(sm["realized"]), "open_cost_krw": B.money(sm["open_cost"])}
            return "", None
        except (AddonError, OSError) as e:
            return " (루시아 몫 장부에 적지 못했다: %s)" % getattr(e, "message", e), None

    def _describe(self, spec, p, body, result, result_id):
        svc = self.svc
        data = {"kind": spec.kind, "path": p["path"], "request": body, "response": result}
        if spec.kind == "order_place":
            label = svc.label(body["symbol"])
            size = ("$%s어치" % body["orderAmount"]) if "orderAmount" in body else "%s주" % body["quantity"]
            price = (" @%s" % body["price"]) if "price" in body else ""
            text = "주문을 접수했다: %s %s %s %s%s · 주문 번호 %s (clientOrderId %s). 접수일 뿐 체결 여부는 toss.orders로 본다" % (
                label, util.SIDE_KO[body["side"]], util.TYPE_KO[body["orderType"]], size, price, result_id, body.get("clientOrderId"))
            data["orderId"] = result_id
            data["clientOrderId"] = body.get("clientOrderId")
        elif spec.kind == "order_modify":
            text = "주문을 정정했다: 새 주문 번호 %s (이전 번호는 쓸 수 없다). 상태는 toss.orders로 본다" % result_id
            data["orderId"] = result_id
        elif spec.kind == "order_cancel":
            text = "주문 취소를 요청했다(취소 접수 번호 %s). 취소가 끝났는지는 toss.orders로 본다" % result_id
            data["orderId"] = result_id
        elif spec.kind == "conditional_order_place":
            text = "조건 주문을 등록했다: %s %s %s주 · 조건 주문 번호 %s (clientOrderId %s)" % (
                svc.label(body["symbol"]), body["type"], body["quantity"], result_id, body.get("clientOrderId"))
            data["conditionalOrderId"] = result_id
            data["clientOrderId"] = body.get("clientOrderId")
        else:
            text = "조건 주문을 취소했다. 상태는 toss.conditional_orders로 본다"
        return text, data
