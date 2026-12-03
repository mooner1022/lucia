"""토스증권 읽기 도구(계좌·보유·시세·주문 내역 등)와 돈 동작이 함께 쓰는 조회 도우미.

도구 함수는 params(dict)를 받아 `Result(text, data)`를 돌려준다. text는 모델이 읽을 짧은 한국어(6 KB 이하),
data는 스크립트·Code mode가 받을 JSON이다. 돈 동작(준비·실행)은 `actions.py`에 있다.
"""

import time
from decimal import Decimal

from lucia_addon import AddonError, Result

from . import book as B
from . import util
from .actions import Actions
from .client import now_kst
from .ledger import Ledger
from .reconcile import Reconciler
from .settings import Settings
from .stocks import StockIndex, country_label
from .util import (clip_lines, country_of, fmt_krw, fmt_money, fmt_pct, fmt_qty, fmt_usd, get_bool, get_date, get_dec,
                   get_int, get_str, get_symbol, get_symbols, kst_text, signed, to_dec)

SEC_TYPE_KO = {
    "STOCK": "주식", "FOREIGN_STOCK": "해외주식", "DEPOSITARY_RECEIPT": "예탁증서", "INFRASTRUCTURE_FUND": "인프라펀드",
    "REIT": "리츠", "ETF": "ETF", "FOREIGN_ETF": "해외 ETF", "ETN": "ETN", "STOCK_WARRANTS": "신주인수권",
}


class Service:
    """애드온 하나가 쥔 토스 서비스: 클라이언트, 설정, 하루 장부, 종목 색인."""

    def __init__(self, client, settings_fn, path_fn, now=now_kst, sleep=time.sleep):
        self.client = client
        self._settings_fn = settings_fn
        self.now = now
        self.sleep = sleep
        self.ledger = Ledger(path_fn("ledger.json"), now)
        self.stocks = StockIndex(path_fn("stocks.json"), client, now)
        self.book = B.Book(path_fn("lucia_book.json"), now)  # 루시아 몫(원금 상한) 장부
        self.reconciler = Reconciler(self)
        self.actions = Actions(self)

    # ── 공용 ──────────────────────────────────────────────

    @property
    def settings(self):
        return Settings(self._settings_fn())

    def account(self):
        return self.client.account_seq(self.settings.account_seq)

    def label(self, symbol, name=None):
        """'삼성전자(005930)' 꼴. 이름은 주어지지 않으면 종목 캐시에서(네트워크 없이)."""
        name = name or self.stocks.name_of(symbol)
        return "%s(%s)" % (name, symbol) if name else symbol

    def stock_info(self, symbol):
        """종목 기본 정보(GET /stocks). 없으면 AddonError(stock_not_found)."""
        got = self.client.get("/api/v1/stocks", "STOCK", params={"symbols": symbol})
        for item in got or []:
            if item.get("symbol", "").upper() == symbol.upper():
                return item
        raise AddonError("stock_not_found", "종목을 찾지 못했다: %s (toss.stock_search로 코드를 찾는다)" % symbol)

    def last_price(self, symbol):
        """(현재가 Decimal, 통화)."""
        got = self.client.get("/api/v1/prices", "MARKET_DATA", params={"symbols": symbol})
        for item in got or []:
            if item.get("symbol", "").upper() == symbol.upper():
                p = to_dec(item.get("lastPrice"))
                if p is not None:
                    return p, item.get("currency")
        raise AddonError("no_price", "현재가를 받지 못했다: %s" % symbol)

    def fx_rate(self):
        """USD→KRW 환율(1 USD = ? KRW). 미확인: 실제 주문이 이 '매수 환율'을 쓰는지는 문서에 없다(추정용)."""
        got = self.client.get("/api/v1/exchange-rate", "MARKET_INFO",
                              params={"baseCurrency": "USD", "quoteCurrency": "KRW"})
        rate = to_dec((got or {}).get("rate"))
        if rate is None or rate <= 0:
            raise AddonError("no_exchange_rate", "환율을 받지 못했다")
        return rate

    def commission_rate(self, country):
        """시장별 매매 수수료율(소수 비율). 적용 기간이 있으면 오늘이 든 것을 고른다. 없으면 None."""
        got = self.client.get("/api/v1/commissions", "ORDER_INFO", account=self.account()) or []
        today = self.now().strftime("%Y-%m-%d")
        best = None
        for c in got:
            if c.get("marketCountry") != country:
                continue
            start, end = c.get("startDate"), c.get("endDate")
            if (start and start > today) or (end and end < today):
                continue
            best = c
        return to_dec(best.get("commissionRate")) if best else None

    # ── 계좌 ──────────────────────────────────────────────

    def accounts(self, params):
        got = self.client.get("/api/v1/accounts", "ACCOUNT") or []
        chosen = self.settings.account_seq or (str(got[0]["accountSeq"]) if got else "")
        lines = ["토스 계좌 %d개(사용 중인 accountSeq: %s)" % (len(got), chosen or "없음")]
        data = []
        for a in got:
            seq = str(a.get("accountSeq"))
            use = seq == chosen
            lines.append("- accountSeq %s · %s · 계좌번호 %s%s" % (
                seq, a.get("accountType", "?"), util.mask_account(a.get("accountNo")), " ← 사용 중" if use else ""))
            data.append({"accountSeq": a.get("accountSeq"), "accountType": a.get("accountType"),
                         "accountNo": util.mask_account(a.get("accountNo")), "selected": use})
        if not got:
            lines.append("종합매매 계좌가 없다.")
        return Result(text="\n".join(lines), data=data)

    def holdings(self, params):
        symbol = get_symbol(params, required=False)
        acct = self.account()
        note = self.reconciler.safe()  # 루시아 몫 정산(실패해도 보유는 보인다)
        q = {"symbol": symbol} if symbol else None
        got = self.client.get("/api/v1/holdings", "ASSET", params=q, account=acct) or {}
        items = got.get("items") or []

        def pair(block):  # {"krw": "..", "usd": ".." | None}
            block = block or {}
            parts = []
            if block.get("krw") not in (None, "0"):
                parts.append(fmt_krw(block["krw"]))
            if block.get("usd") is not None:
                parts.append(fmt_usd(block["usd"]))
            return " + ".join(parts) if parts else "0원"

        def spair(block):
            block = block or {}
            parts = []
            if block.get("krw") not in (None, "0"):
                parts.append(signed(block["krw"], "KRW"))
            if block.get("usd") is not None:
                parts.append(signed(block["usd"], "USD"))
            return " + ".join(parts) if parts else "0원"

        mv = (got.get("marketValue") or {}).get("amount")
        pl = got.get("profitLoss") or {}
        dpl = got.get("dailyProfitLoss") or {}
        lines = ["계좌 %s · 보유 %d종목%s" % (acct, len(items), " (%s만)" % symbol if symbol else ""),
                 "평가금액 %s (투자원금 %s)" % (pair(mv), pair(got.get("totalPurchaseAmount"))),
                 "손익 %s (%s) · 일간 %s (%s) — 환율 환산 기준 손익률" % (
                     spair(pl.get("amount")), fmt_pct(pl.get("rate")), spair(dpl.get("amount")), fmt_pct(dpl.get("rate")))]
        compact = []
        for it in items:
            cur = it.get("currency", "KRW")
            mkv, p, d = it.get("marketValue") or {}, it.get("profitLoss") or {}, it.get("dailyProfitLoss") or {}
            lines.append("- %s %s주 · 평균 %s · 현재 %s · 평가 %s · 손익 %s(%s) · 일간 %s(%s)" % (
                self.label(it.get("symbol", "?"), it.get("name")), fmt_qty(it.get("quantity")),
                fmt_money(it.get("averagePurchasePrice"), cur), fmt_money(it.get("lastPrice"), cur),
                fmt_money(mkv.get("amount"), cur), signed(p.get("amount"), cur), fmt_pct(p.get("rate")),
                signed(d.get("amount"), cur), fmt_pct(d.get("rate"))))
            compact.append({
                "symbol": it.get("symbol"), "name": it.get("name"), "market": it.get("marketCountry"), "currency": cur,
                "quantity": it.get("quantity"), "lastPrice": it.get("lastPrice"),
                "averagePurchasePrice": it.get("averagePurchasePrice"), "marketValue": mkv.get("amount"),
                "purchaseAmount": mkv.get("purchaseAmount"), "profitLoss": p.get("amount"), "profitLossRate": p.get("rate"),
                "dailyProfitLoss": d.get("amount"), "dailyProfitLossRate": d.get("rate")})
        st = self.book.snapshot()
        principal = self.settings.lucia_principal_krw
        if principal > 0 or st["positions"] or st["pending"]:
            sm = B.summary(st, principal)
            lines.append("루시아 몫: 원금 상한 %s · 가용 %s · 보유 원가 %s · 예약 %s (자세히는 toss.budget)" % (
                fmt_krw(sm["principal"]), fmt_krw(sm["available"]), fmt_krw(sm["open_cost"]), fmt_krw(sm["reserved"])))
        if note:
            lines.append("(%s)" % note)
        data = {"accountSeq": acct, "totalPurchaseAmount": got.get("totalPurchaseAmount"),
                "marketValue": (got.get("marketValue") or {}), "profitLoss": pl, "dailyProfitLoss": dpl, "items": compact}
        return Result(text=clip_lines(lines), data=data)

    def buying_power(self, params):
        symbol = get_symbol(params, required=False)
        currency = get_str(params, "currency", required=False, upper=True, choices=("KRW", "USD"))
        qty = get_dec(params, "quantity", required=False)
        price = get_dec(params, "price", required=False)
        acct = self.account()
        info = self.stock_info(symbol) if symbol else None
        if info and not currency:
            currency = info.get("currency")
        lines, data = [], {"accountSeq": acct}
        for cur in ([currency] if currency else ["KRW", "USD"]):
            got = self.client.get("/api/v1/buying-power", "ORDER_INFO", params={"currency": cur}, account=acct) or {}
            lines.append("주문 가능 금액(현금 기준) %s" % fmt_money(got.get("cashBuyingPower"), cur))
            data.setdefault("buyingPower", {})[cur] = got.get("cashBuyingPower")
        if info:
            label = self.label(symbol, info.get("name"))
            got = self.client.get("/api/v1/sellable-quantity", "ORDER_INFO", params={"symbol": symbol}, account=acct) or {}
            lines.append("%s 판매 가능 수량 %s주" % (label, fmt_qty(got.get("sellableQuantity"))))
            data["sellableQuantity"] = got.get("sellableQuantity")
            country = country_of(info.get("market"))
            rate = self.commission_rate(country) if country else None
            if rate is not None:
                text = "%s 수수료율 %s%%" % (country_label(info.get("market")), util.plain(rate * 100))
                data["commissionRate"] = str(rate)
                if qty and price:
                    fee = qty * price * rate
                    text += " — %s주 × %s 기준 약 %s" % (fmt_qty(qty), fmt_money(price, info.get("currency")),
                                                          fmt_money(util.round2(fee), info.get("currency")))
                    data["commissionEstimate"] = str(util.round2(fee))
                lines.append(text)
        return Result(text="\n".join(lines), data=data)

    # ── 시세 ──────────────────────────────────────────────

    def quote(self, params):
        symbols = get_symbols(params, "symbols") if params.get("symbols") else []
        book = get_symbol(params, "orderbook_symbol", required=False)
        if not symbols and not book:
            raise util.bad("symbols(종목 코드 목록)나 orderbook_symbol이 필요하다")
        lines, data = [], {}
        if symbols:
            # 미확인: 국내·미국 종목을 섞어 부를 수 있는지, 모르는 종목이 섞이면 전체가 404인지 문서에 없다(오류로 그대로 알린다).
            got = self.client.get("/api/v1/prices", "MARKET_DATA", params={"symbols": ",".join(symbols)}) or []
            data["prices"] = got
            seen = set()
            for it in got:
                sym = it.get("symbol", "?")
                seen.add(sym.upper())
                lines.append("%s %s · %s" % (self.label(sym), fmt_money(it.get("lastPrice"), it.get("currency")),
                                             kst_text(it.get("timestamp"))))
            missing = [s for s in symbols if s not in seen]
            if missing:
                lines.append("(시세가 없는 종목: %s)" % ", ".join(missing))
        if book:
            ob = self.client.get("/api/v1/orderbook", "MARKET_DATA", params={"symbol": book}) or {}
            cur = ob.get("currency", "KRW")
            data["orderbook"] = ob
            lines.append("호가 %s · %s" % (self.label(book), kst_text(ob.get("timestamp"))))
            asks = (ob.get("asks") or [])[:5]
            bids = (ob.get("bids") or [])[:5]
            for i, a in reversed(list(enumerate(asks, 1))):
                lines.append("  매도%d %s × %s" % (i, fmt_money(a.get("price"), cur), fmt_qty(a.get("volume"))))
            for i, b in enumerate(bids, 1):
                lines.append("  매수%d %s × %s" % (i, fmt_money(b.get("price"), cur), fmt_qty(b.get("volume"))))
        return Result(text=clip_lines(lines), data=data)

    def candles(self, params):
        symbol = get_symbol(params)
        interval = get_str(params, "interval", required=False, choices=("1m", "1d"), default="1d")
        count = get_int(params, "count", 30, 1, 200)
        before = get_str(params, "before", required=False)
        q = {"symbol": symbol, "interval": interval, "count": count}
        if before:
            q["before"] = before
        if "adjusted" in params:
            q["adjusted"] = "true" if get_bool(params, "adjusted", True) else "false"
        got = self.client.get("/api/v1/candles", "MARKET_DATA_CHART", params=q) or {}
        candles = got.get("candles") or []
        if not candles:
            return Result(text="%s 캔들이 없다." % self.label(symbol), data={"symbol": symbol, "interval": interval, "candles": []})
        cur = candles[0].get("currency", "KRW")
        newest, oldest = candles[0], candles[-1]
        hi = max(to_dec(c.get("highPrice"), Decimal(0)) for c in candles)
        lo = min(to_dec(c.get("lowPrice"), Decimal(0)) for c in candles)
        first_close, last_close = to_dec(oldest.get("closePrice")), to_dec(newest.get("closePrice"))
        change = ""
        if first_close and last_close and first_close != 0:
            change = " · 기간 등락 %s" % fmt_pct(last_close / first_close - 1)

        def when(c):
            ts = c.get("timestamp", "")
            return ts[:10] if interval == "1d" else kst_text(ts)

        lines = ["%s %s봉 %d개(%s ~ %s, 최신순) · 마지막 종가 %s · 기간 고가 %s / 저가 %s%s" % (
            self.label(symbol), "일" if interval == "1d" else "분", len(candles), when(oldest), when(newest),
            fmt_money(newest.get("closePrice"), cur), fmt_money(hi, cur), fmt_money(lo, cur), change)]
        for c in candles[:40]:
            lines.append("%s 시%s 고%s 저%s 종%s 거래량%s" % (
                when(c), util.format_thousands(util.plain(to_dec(c["openPrice"], Decimal(0)))),
                util.format_thousands(util.plain(to_dec(c["highPrice"], Decimal(0)))),
                util.format_thousands(util.plain(to_dec(c["lowPrice"], Decimal(0)))),
                util.format_thousands(util.plain(to_dec(c["closePrice"], Decimal(0)))), fmt_qty(c.get("volume"))))
        if len(candles) > 40:
            lines.append("…(앞 40개만 보인다. 전체 %d개는 data에 있다)" % len(candles))
        if got.get("nextBefore"):
            lines.append("더 오래된 봉은 before=%s로 이어 받는다" % got["nextBefore"])
        data = {"symbol": symbol, "interval": interval, "currency": cur, "nextBefore": got.get("nextBefore"),
                "columns": ["timestamp", "open", "high", "low", "close", "volume"],
                "candles": [[c.get("timestamp"), c.get("openPrice"), c.get("highPrice"), c.get("lowPrice"),
                             c.get("closePrice"), c.get("volume")] for c in candles]}
        return Result(text=clip_lines(lines), data=data)

    def stock_search(self, params):
        query = get_str(params, "query")
        market = get_str(params, "market", required=False, upper=True)
        limit = get_int(params, "limit", 10, 1, 30)
        refresh = get_bool(params, "refresh", False)
        rows, note, total = self.stocks.search(query, market=market, limit=limit, force=refresh)
        lines = []
        for r in rows:
            kind = SEC_TYPE_KO.get(r["t"], r["t"])
            lines.append("%s (%s) · %s · %s%s" % (r["n"], r["s"], r["m"], kind, "" if r["c"] else " · 우선주"))
        if not rows:
            lines.append("'%s'에 맞는 종목이 없다(이름은 한글만, 티커는 영문 코드로 찾는다)." % query)
        elif total > len(rows):
            lines.append("…%d개 중 %d개만 보인다. 더 좁혀 찾는다" % (total, len(rows)))
        if note:
            lines.append("(%s)" % note)
        data = [{"symbol": r["s"], "name": r["n"], "market": r["m"], "securityType": r["t"], "isCommonShare": r["c"]}
                for r in rows]
        return Result(text="\n".join(lines), data=data)

    def market(self, params):
        want_rate = get_bool(params, "exchange_rate", True)
        cal = get_str(params, "calendar", required=False, upper=True, choices=("KR", "US", "ALL", "NONE"), default="ALL")
        day = get_date(params, "date")
        lines, data = [], {}
        if want_rate:
            r = self.client.get("/api/v1/exchange-rate", "MARKET_INFO",
                                params={"baseCurrency": "USD", "quoteCurrency": "KRW"}) or {}
            data["exchangeRate"] = r
            lines.append("환율 1 USD = %s (매매기준율 %s, 유효 %s ~ %s; 참고용 표시 환율)" % (
                fmt_krw(r.get("rate")), fmt_krw(r.get("midRate")), kst_text(r.get("validFrom"), False),
                kst_text(r.get("validUntil"), False)))
        q = {"date": day.isoformat()} if day else None
        if cal in ("KR", "ALL"):
            c = self.client.get("/api/v1/market-calendar/KR", "MARKET_INFO", params=q) or {}
            data["calendarKR"] = c
            lines.append("국내 장 (통합 KRX+NXT, 한국시간)")
            for key, name in (("previousBusinessDay", "전 영업일"), ("today", "오늘"), ("nextBusinessDay", "다음 영업일")):
                d = c.get(key) or {}
                integ = d.get("integrated")
                if not integ:
                    lines.append("  %s %s: 휴장" % (name, d.get("date", "?")))
                    continue
                parts = []
                for k, label in (("preMarket", "프리"), ("regularMarket", "정규"), ("afterMarket", "애프터")):
                    s = integ.get(k)
                    parts.append("%s %s–%s" % (label, kst_text(s["startTime"], False), kst_text(s["endTime"], False)) if s else "%s 없음" % label)
                lines.append("  %s %s: %s" % (name, d.get("date", "?"), " · ".join(parts)))
        if cal in ("US", "ALL"):
            c = self.client.get("/api/v1/market-calendar/US", "MARKET_INFO", params=q) or {}
            data["calendarUS"] = c
            lines.append("미국 장 (한국시간 표기, 날짜는 미국 현지)")
            for key, name in (("previousBusinessDay", "전 영업일"), ("today", "오늘"), ("nextBusinessDay", "다음 영업일")):
                d = c.get(key) or {}
                parts = []
                for k, label in (("dayMarket", "데이"), ("preMarket", "프리"), ("regularMarket", "정규"), ("afterMarket", "애프터")):
                    s = d.get(k)
                    if s:
                        parts.append("%s %s–%s" % (label, kst_text(s["startTime"]), kst_text(s["endTime"])))
                lines.append("  %s %s: %s" % (name, d.get("date", "?"), " · ".join(parts) if parts else "휴장"))
        return Result(text=clip_lines(lines), data=data)

    # ── 주문·거래 내역 ────────────────────────────────────

    def _order_line(self, o, mine=()):
        cur = o.get("currency", "KRW")
        ex = o.get("execution") or {}
        what = "%s %s" % (util.SIDE_KO.get(o.get("side"), o.get("side")), util.TYPE_KO.get(o.get("orderType"), o.get("orderType")))
        # orderAmount: 사양은 "금액 기반 US 시장가 매수에만(USD), 그 외 null"이지만 실제 토스는 국내 지정가 수량 주문에도 수량 × 가격
        # (원화)을 채운다(2026-11-27 운영). 그래서 수량이 있으면 수량으로 보이고, 금액은 수량이 없을 때만 주문 통화로 보인다.
        qty = to_dec(o.get("quantity"))
        if qty is not None and qty > 0:
            size = "%s주" % fmt_qty(qty)
        elif o.get("orderAmount"):
            size = "%s어치" % fmt_money(o["orderAmount"], cur)
        else:
            size = "%s주" % fmt_qty(o.get("quantity"))
        if o.get("price"):
            size += " @%s" % fmt_money(o["price"], cur)
        tif = "" if o.get("timeInForce") in (None, "DAY") else " [%s]" % o["timeInForce"]
        if o.get("orderId") in mine:
            tif += " [루시아 몫]"
        return "%s | %s %s %s%s | %s | 체결 %s/%s | %s" % (
            o.get("orderId"), self.label(o.get("symbol", "?")), what, size, tif,
            util.STATUS_KO.get(o.get("status"), o.get("status")), fmt_qty(ex.get("filledQuantity")),
            fmt_qty(o.get("quantity")), kst_text(o.get("orderedAt")))

    def orders(self, params):
        acct = self.account()
        note = self.reconciler.safe()  # 루시아 몫 정산(실패해도 내역은 보인다)
        st = self.book.snapshot()
        mine = {e.get("order_id") for e in st["pending"].values() if e["kind"] == "order" and e.get("order_id")}
        oid = get_str(params, "order_id", required=False)
        if oid:
            if not util.re.match(r"^[A-Za-z0-9_\-=.~]{1,200}$", oid):
                raise util.bad("order_id 형식이 올바르지 않다")
            o = self.client.get("/api/v1/orders/" + util.quote(oid), "ORDER_HISTORY", account=acct) or {}
            ex = o.get("execution") or {}
            cur = o.get("currency", "KRW")
            lines = [self._order_line(o, mine)]
            if to_dec(ex.get("filledQuantity"), Decimal(0)) > 0:
                lines.append("체결: 평균 %s · 금액 %s · 수수료 %s · 세금 %s · 최종 체결 %s · 결제 예정 %s" % (
                    fmt_money(ex.get("averageFilledPrice"), cur), fmt_money(ex.get("filledAmount"), cur),
                    fmt_money(ex.get("commission"), cur), fmt_money(ex.get("tax"), cur) if ex.get("tax") else "0",
                    kst_text(ex.get("filledAt")), ex.get("settlementDate") or "-"))
            if o.get("canceledAt"):
                lines.append("취소 시각 %s" % kst_text(o["canceledAt"]))
            if note:
                lines.append("(%s)" % note)
            return Result(text="\n".join(lines), data=o)
        status = get_str(params, "status", required=False, upper=True, choices=("OPEN", "CLOSED"), default="OPEN")
        q = {"status": status}
        symbol = get_symbol(params, required=False)
        if symbol:
            q["symbol"] = symbol
        for key in ("from", "to"):
            d = get_date(params, key)
            if d:
                q[key] = d.isoformat()
        if status == "CLOSED":
            q["limit"] = get_int(params, "limit", 20, 1, 100)
            if params.get("cursor"):
                q["cursor"] = get_str(params, "cursor")
        got = self.client.get("/api/v1/orders", "ORDER_HISTORY", params=q, account=acct) or {}
        orders = got.get("orders") or []
        head = "%s 주문 %d건%s" % ("진행 중" if status == "OPEN" else "종료된", len(orders), " (%s)" % symbol if symbol else "")
        lines = [head + " — 주문 번호 | 종목 주문 | 상태 | 체결 | 접수"]
        lines += [self._order_line(o, mine) for o in orders]
        if got.get("hasNext") and got.get("nextCursor"):
            lines.append("다음 쪽: cursor=%s" % got["nextCursor"])
        if note:
            lines.append("(%s)" % note)
        return Result(text=clip_lines(lines, note="건"), data={"accountSeq": acct, **got})

    def transactions(self, params):
        acct = self.account()
        q = {"limit": get_int(params, "limit", 20, 1, 100)}
        types = params.get("types")
        if types:
            if isinstance(types, str):
                types = [t for t in types.split(",") if t.strip()]
            bad = [t for t in types if str(t).strip().upper() not in util.TXN_KO]
            if bad or not isinstance(types, list):
                raise util.bad("types는 %s 중에서 골라야 한다" % "·".join(util.TXN_KO))
            q["transactionTypes"] = ",".join(str(t).strip().upper() for t in types)
        for key in ("from", "to"):
            d = get_date(params, key)
            if d:
                q[key] = d.isoformat()
        if params.get("cursor"):
            q["cursor"] = get_str(params, "cursor")
        got = self.client.get("/api/v1/transactions", "TRANSACTION", params=q, account=acct) or {}
        items = got.get("transactions") or []
        lines = ["거래내역 %d건(결제일 기준, 미결제 먼저)" % len(items)]
        for t in items:
            cur = t.get("currency", "KRW")
            kind = util.TXN_KO.get(t.get("transactionType"), t.get("transactionType"))
            what = kind
            if t.get("symbol"):
                what += " " + self.label(t["symbol"])
            if t.get("quantity"):
                what += " %s주" % fmt_qty(t["quantity"])
            if t.get("filledPrice"):
                what += " @%s" % fmt_money(t["filledPrice"], cur)
            if t.get("isCancellation"):
                what += " (취소)"
            lines.append("%s | %s | 금액 %s | 수수료 %s | 정산 %s | %s" % (
                t.get("settlementDate", "-"), what, fmt_money(t.get("amount"), cur) if t.get("amount") else "-",
                fmt_money(t.get("commission"), cur), fmt_money(t.get("netAmount"), cur) if t.get("netAmount") else "-",
                "결제 완료" if t.get("settled") else "미결제"))
        if got.get("hasNext") and got.get("nextCursor"):
            lines.append("다음 쪽: cursor=%s" % got["nextCursor"])
        return Result(text=clip_lines(lines, note="건"), data={"accountSeq": acct, **got})

    def cond_line(self, c):
        cur = "USD" if c.get("market") == "US" else "KRW"
        legs = []
        for key, n in (("first", "1"), ("second", "2")):
            leg = c.get(key)
            if not leg:
                continue
            piece = "%s)%s 감시가 %s" % (n, util.SIDE_KO.get(leg.get("orderSide"), leg.get("orderSide")),
                                       fmt_money(leg.get("triggerPrice"), cur))
            if leg.get("orderPrice"):
                piece += " → 주문가 %s" % fmt_money(leg["orderPrice"], cur)
            piece += " [%s]" % util.COND_STATUS_KO.get(leg.get("status"), leg.get("status"))
            if leg.get("triggeredOrderId"):
                piece += " 주문 %s" % leg["triggeredOrderId"]
            legs.append(piece)
        return "%s | %s %s %s주 %s | %s | %s | 만료 %s" % (
            c.get("conditionalOrderId"), self.label(c.get("symbol", "?")), c.get("type"), fmt_qty(c.get("quantity")),
            util.TYPE_KO.get(c.get("orderType"), c.get("orderType")), util.COND_STATUS_KO.get(c.get("status"), c.get("status")),
            " ".join(legs), c.get("expireDate", "-"))

    def conditional_orders(self, params):
        acct = self.account()
        cid = get_str(params, "conditional_order_id", required=False)
        if cid:
            if not util.re.match(r"^[A-Za-z0-9_\-=.~]{1,200}$", cid):
                raise util.bad("conditional_order_id 형식이 올바르지 않다")
            c = self.client.get("/api/v1/conditional-orders/" + util.quote(cid), "CONDITIONAL_ORDER_HISTORY", account=acct) or {}
            return Result(text=self.cond_line(c), data=c)
        status = get_str(params, "status", required=False, upper=True, choices=("OPEN", "CLOSED"), default="OPEN")
        q = {"status": status, "limit": get_int(params, "limit", 20, 1, 100)}
        symbol = get_symbol(params, required=False)
        if symbol:
            q["symbol"] = symbol
        if params.get("cursor"):
            q["cursor"] = get_str(params, "cursor")
        got = self.client.get("/api/v1/conditional-orders", "CONDITIONAL_ORDER_HISTORY", params=q, account=acct) or {}
        items = got.get("conditionalOrders") or []
        lines = ["%s 조건 주문 %d건(앱에서 만든 것도 포함)" % ("진행 중" if status == "OPEN" else "종료된", len(items))]
        lines += [self.cond_line(c) for c in items]
        if got.get("hasNext") and got.get("nextCursor"):
            lines.append("다음 쪽: cursor=%s" % got["nextCursor"])
        return Result(text=clip_lines(lines, note="건"), data={"accountSeq": acct, **got})

    # ── 루시아 몫 ─────────────────────────────────────────

    def budget(self, params):
        """루시아 몫(원금 상한 장부): 정산한 뒤 원금·실현 손익·보유 원가·예약·가용과 보유·진행 중 주문·최근 내역."""
        self.reconciler.reconcile()
        st = self.book.snapshot()
        principal = self.settings.lucia_principal_krw
        sm = B.summary(st, principal)
        values, fx = {}, None
        if st["positions"]:  # 현재 평가: 시세 한 번(달러 종목이 있으면 환율 한 번). 못 받으면 건너뛴다
            try:
                prices = self.client.get("/api/v1/prices", "MARKET_DATA", params={"symbols": ",".join(sorted(st["positions"]))}) or []
                for it in prices:
                    pos = st["positions"].get(it.get("symbol"))
                    price = to_dec(it.get("lastPrice"))
                    if pos and price is not None:
                        native = B.dec(pos["qty"]) * price
                        if it.get("currency") == "USD":
                            fx = fx or self.fx_rate()
                            native *= fx
                        values[it["symbol"]] = native
            except AddonError as e:
                if e.code in ("ip_not_allowed", "bad_credentials", "token_revoked", "no_credentials"):
                    raise
        lines = ["루시아 몫 — 원금 상한 %s%s" % (fmt_krw(sm["principal"]), "(0원이라 매수하지 않는다)" if sm["principal"] <= 0 else ""),
                 "가용 %s = 원금 %s + 실현 손익 %s − 보유 원가 %s − 예약 %s" % (
                     fmt_krw(sm["available"]), fmt_krw(sm["principal"]), signed(sm["realized"], "KRW") if sm["realized"] else "0원",
                     fmt_krw(sm["open_cost"]), fmt_krw(sm["reserved"]))]
        positions = []
        if st["positions"]:
            lines.append("보유(루시아가 산 것) %d종목:" % len(st["positions"]))
        for sym, pos in sorted(st["positions"].items()):
            cost = B.dec(pos["cost_krw"])
            text = "- %s %s주 · 원가 %s" % (self.label(sym), fmt_qty(pos["qty"]), fmt_krw(cost))
            item = {"symbol": sym, "qty": pos["qty"], "cost_krw": pos["cost_krw"]}
            if sym in values:
                text += " · 현재 평가 약 %s(%s)" % (fmt_krw(util.round2(values[sym])), signed(util.round2(values[sym] - cost), "KRW"))
                item["value_krw"] = str(util.round2(values[sym]))
            lines.append(text)
            positions.append(item)
        pending = []
        if st["pending"]:
            lines.append("진행 중인 주문 %d건:" % len(st["pending"]))
        for e in st["pending"].values():
            if e["kind"] == "order":
                size = ("$%s어치" % e["amount"]) if e.get("amount") else "%s주" % fmt_qty(e.get("qty"))
                text = "- %s %s %s%s%s · 체결 %s · 예약 %s%s" % (
                    util.SIDE_KO.get(e["side"]), self.label(e["symbol"]), size, (" @" + e["price"]) if e.get("price") else " 시장가",
                    " [조건 주문에서 발동]" if e.get("parent") else "", fmt_qty(e.get("acct_qty")), fmt_krw(e["reserved_krw"]),
                    " · 결과 모름(주문을 찾는 중)" if e.get("unknown") else "")
            else:
                text = "- 조건 주문 %s %s %s주 · 예약 %s%s%s" % (
                    e["ctype"], self.label(e["symbol"]), fmt_qty(e["qty"]), fmt_krw(e["reserved_krw"]),
                    (" · 매도 수량 %s주 묶음" % fmt_qty(e["sell_qty"])) if B.dec(e.get("sell_qty")) > 0 else "",
                    " · 결과 모름(등록을 찾는 중)" if e.get("unknown") else "")
            lines.append(text)
            pending.append({k: e.get(k) for k in ("kind", "key", "order_id", "cond_id", "side", "ctype", "symbol", "qty", "price",
                                                    "reserved_krw", "acct_qty", "unknown", "parent")})
        unresolved = B.unresolved(st)
        unresolved_data = []
        if unresolved:
            lines.append("확인되지 않은 주문 %d건(결과를 몰라 예약을 계속 잡아 둔다. 카드 없는 매수는 이것이 풀릴 때까지 막힌다):" % len(unresolved))
            for e in unresolved:
                what = ("조건 주문 %s" % e["ctype"]) if e["kind"] == "cond" else util.SIDE_KO.get(e["side"])
                lines.append("- %s %s %s주 · 예약 %s · 접수 %s — 닮은 주문이 하나로 정해지거나 목록에 없음이 확인되면 풀린다" % (
                    what, self.label(e["symbol"]), fmt_qty(e.get("qty")), fmt_krw(e["reserved_krw"]), kst_text(e["placed_at"])))
                unresolved_data.append({k: e.get(k) for k in ("kind", "key", "side", "ctype", "symbol", "qty", "price",
                                                              "reserved_krw", "placed_at")})
            lines.append("  직접 풀려면 토스 앱에서 주문을 확인한 뒤 lucia_book.json의 해당 항목(pending)을 지운다(사용자만).")
        recent = st["history"][-10:]
        if recent:
            lines.append("최근 내역(오래된 것부터):")
            lines += ["- %s %s" % (kst_text(h["at"]), h["text"]) for h in recent]
        data = {"principal_krw": B.money(sm["principal"]), "realized_krw": B.money(sm["realized"]),
                "open_cost_krw": B.money(sm["open_cost"]), "reserved_krw": B.money(sm["reserved"]),
                "available_krw": B.money(sm["available"]), "positions": positions, "pending": pending, "unresolved": unresolved_data,
                "history": st["history"][-20:]}
        return Result(text=clip_lines(lines), data=data)
