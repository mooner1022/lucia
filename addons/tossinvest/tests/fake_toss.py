"""가짜 토스증권 서버(시험용). http.server를 스레드에서 띄운다. 실제 토스 API를 부르지 않는다.

흉내 내는 것(제안 addons.md 5.5):
- 클라이언트 하나에 유효한 토큰은 하나: 새로 받으면 앞의 것은 401 token-revoked.
- 429 + Retry-After, 403 ip-not-allowed(토큰 발급은 OAuth2 꼴 access_denied), 401 invalid_client.
- clientOrderId 중복(같은 본문은 같은 주문, 처리 중은 409, 다른 본문은 422 idempotency-key-conflict).
- 1억 원 이상 400 confirm-high-value-required, 장 마감 422 order-hours-closed.
- 주문은 접수하고도 응답이 사라지는 경우(drop·stall): 재전송의 멱등성 시험용.
필드 이름과 응답 모양은 openapi.json(v1.2.28)을 따른다.
"""

import json
import socket
import threading
import time
import urllib.parse
import warnings
from decimal import Decimal
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

STOCKS = {
    "005930": {"name": "삼성전자", "market": "KOSPI", "currency": "KRW", "price": "70000"},
    "035720": {"name": "카카오", "market": "KOSPI", "currency": "KRW", "price": "50000"},
    "0101N0": {"name": "영숫자코드", "market": "KOSDAQ", "currency": "KRW", "price": "10000"},
    "999999": {"name": "거래정지주", "market": "KOSPI", "currency": "KRW", "price": "1000", "suspended": True},
    "AAPL": {"name": "애플", "market": "NASDAQ", "currency": "USD", "price": "190.50"},
    "NVDA": {"name": "엔비디아", "market": "NASDAQ", "currency": "USD", "price": "120.00"},
    "KO": {"name": "코카콜라", "market": "NYSE", "currency": "USD", "price": "62.10"},
}
UNIVERSE = {  # /stocks/all?market=
    "KOSPI": [("005930", "삼성전자", "STOCK", True), ("005935", "삼성전자우", "STOCK", False),
              ("035720", "카카오", "STOCK", True), ("999999", "거래정지주", "STOCK", True)],
    "KOSDAQ": [("0101N0", "영숫자코드", "STOCK", True), ("247540", "에코프로비엠", "STOCK", True)],
    "KR_ETC": [("069500", "KODEX 200", "ETF", True)],
    "NASDAQ": [("AAPL", "애플", "STOCK", True), ("NVDA", "엔비디아", "STOCK", True)],
    "NYSE": [("KO", "코카콜라", "STOCK", True)],
    "AMEX": [("SPY", "SPDR S&P 500", "ETF", True)],
    "US_ETC": [],
}


def _plain(d):
    text = format(Decimal(d), "f")
    return text.rstrip("0").rstrip(".") if "." in text else text


def err(status, code, message="", data=None):
    e = {"requestId": "REQ-TEST", "code": code, "message": message or code}
    if data:
        e["data"] = data
    return status, {"error": e}


class FakeToss:
    def __init__(self):
        self.lock = threading.RLock()
        self.client_id = "test-client"
        self.client_secret = "test-secret"
        self.current_token = None
        self.revoked = set()
        self.expired = set()
        self.tokens_issued = 0
        self.expires_in = 86400
        self.ip_blocked = False
        self.token_edge_blocked = False  # 토큰 발급이 403 edge-blocked(허용 IP 문제가 아니다)
        self.force_429 = 0  # 다음 N번(토큰 발급 제외)은 429
        self.retry_after = "1"
        self.hours_closed = False
        self.drop_orders = 0  # 다음 N번의 주문 생성: 접수는 하되 응답 없이 연결을 끊는다
        self.stall_orders = 0  # 다음 N번의 주문 생성: 접수하고 stall_seconds 동안 응답하지 않는다
        self.stall_seconds = 1.0
        self.in_progress_orders = 0  # 다음 N번의 주문 생성: 409 request-in-progress(접수하지 않는다)
        self.fail_server_orders = 0  # 다음 N번의 주문 생성: 접수한 뒤 500을 낸다
        self.fail_markets = set()  # /stocks/all에서 500을 낼 시장
        self.fx = "1400.00"
        self.calls = []
        self.orders = {}
        self.idem = {}
        self.cond = {}
        self.cond_idem = {}
        self.seq = 0
        self.accounts = [{"accountNo": "123-45-678901", "accountSeq": 1, "accountType": "BROKERAGE"}]
        self.buying_power = {"KRW": "5000000", "USD": "1000.00"}
        self.sellable = {"005930": "10", "AAPL": "3.5"}
        # 체결·보유(루시아 몫 시험용). static_holdings가 참이면 보유는 고정 예시, 거짓이면 held(체결이 갱신한다)에서 만든다.
        self.static_holdings = True
        self.held = {}
        self.auto_fill = False  # 주문을 접수하는 즉시 전량 체결(지정가는 그 가격, 시장가는 시세)
        self.kr_commission = Decimal("0.00015")
        self.us_commission = Decimal("0.001")
        self.kr_sell_tax = Decimal("0.0015")
        self.fee_null = False  # 체결돼도 수수료·세금을 null로 내린다
        self.closed_has_next = False  # 종료 주문 목록이 쪽을 더 가진 것처럼(목록이 불완전하다)
        self.cond_has_next = False  # 진행 중 조건 주문 목록도 같다
        self.warnings = {"035720": [{"warningType": "OVERHEATED", "exchange": "KRX",
                                     "startDate": "2026-11-25", "endDate": None}]}
        self.httpd = None
        self.thread = None

    # ── 수명 ──────────────────────────────────────────────

    def start(self):
        # SDK의 Http가 오류 응답(HTTPError)을 닫지 않아 나는 ResourceWarning은 시험 대상이 아니라 끈다.
        warnings.filterwarnings("ignore", category=ResourceWarning)
        fake = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.0"

            def log_message(self, *a):
                pass

            def _serve(self):
                fake.handle(self)

            do_GET = do_POST = do_DELETE = _serve

        self.httpd = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.httpd.daemon_threads = True
        self.thread = threading.Thread(target=lambda: self.httpd.serve_forever(poll_interval=0.01), daemon=True)
        self.thread.start()
        return self

    @property
    def url(self):
        return "http://127.0.0.1:%d" % self.httpd.server_address[1]

    def stop(self):
        if self.httpd:
            self.httpd.shutdown()
            self.httpd.server_close()

    # ── 시험 보조 ─────────────────────────────────────────

    def calls_to(self, method, path_prefix):
        with self.lock:
            return [c for c in self.calls if c["method"] == method and c["path"].startswith(path_prefix)]

    def issue_token_elsewhere(self):
        """다른 프로세스가 같은 키로 토큰을 받은 것처럼: 지금 토큰이 끊긴다."""
        with self.lock:
            return self._issue()

    def expire_current(self):
        with self.lock:
            if self.current_token:
                self.expired.add(self.current_token)

    def _issue(self):
        self.tokens_issued += 1
        if self.current_token:
            self.revoked.add(self.current_token)
        self.current_token = "tok-%d" % self.tokens_issued
        return self.current_token

    def next_id(self, prefix):
        self.seq += 1
        return "%s_%04d_%s" % (prefix, self.seq, "abcdefghijklmnopqrstuvwxyz0123456789"[: 40])

    # ── 체결 흉내(루시아 몫 시험용) ────────────────────────

    def go_dynamic(self, owner=None):
        """보유·판매 가능 수량을 체결이 갱신하는 모드로(owner: 사용자가 원래 가진 주식 {종목: 수량})."""
        self.static_holdings = False
        self.sellable = {}
        self.held = {k: Decimal(str(v)) for k, v in (owner or {}).items()}

    def fill(self, oid, qty=None, price=None, close=False):
        """주문을 qty주(None이면 남은 전량) 더 체결한다. 누적 평균가·금액·수수료·세금을 다시 계산하고 보유를 갱신한다.
        금액 주문(quantity 0)은 qty를 주고, 다 채웠으면 close=True."""
        with self.lock:
            o = self.orders[oid]
            ex = o["execution"]
            total = Decimal(o["quantity"] or 0)
            done = Decimal(ex["filledQuantity"])
            add = Decimal(str(qty)) if qty is not None else total - done
            if price is None:
                price = Decimal(o["price"]) if o.get("price") else Decimal(STOCKS[o["symbol"]]["price"])
            price = Decimal(str(price))
            amount = Decimal(ex["filledAmount"] or 0) + add * price
            done += add
            kr = o["currency"] == "KRW"
            ex["filledQuantity"] = _plain(done)
            ex["filledAmount"] = _plain(amount)
            ex["averageFilledPrice"] = _plain(amount / done)
            if self.fee_null:
                ex["commission"], ex["tax"] = None, None
            else:
                comm = amount * (self.kr_commission if kr else self.us_commission)
                tax = amount * self.kr_sell_tax if (kr and o["side"] == "SELL") else Decimal(0)
                q = Decimal(1) if kr else Decimal("0.01")
                ex["commission"] = _plain(comm.quantize(q))
                ex["tax"] = _plain(tax.quantize(q))
            ex["filledAt"] = "2026-11-27T10:35:00+09:00"
            if close or (total and done >= total):
                o["status"] = "FILLED"
            else:
                o["status"] = "PARTIAL_FILLED"
            held = self.held.get(o["symbol"], Decimal(0))
            self.held[o["symbol"]] = held + add if o["side"] == "BUY" else held - add

    def trigger_cond(self, cid, leg="first"):
        """조건 주문의 한 조건이 발동한 것처럼: 주문이 생기고 triggeredOrderId가 채워진다."""
        with self.lock:
            c = self.cond[cid]
            lg = c[leg]
            body = {"symbol": c["symbol"], "side": lg["orderSide"], "orderType": c["orderType"], "quantity": c["quantity"]}
            if lg.get("orderPrice"):
                body["price"] = lg["orderPrice"]
            oid = self._new_order(body, None)
            lg["triggeredOrderId"] = oid
            lg["status"] = "ORDERED"
            c["status"] = "ORDERED"
            return oid

    # ── 요청 처리 ─────────────────────────────────────────

    @staticmethod
    def send(h, status, body, headers=None):
        raw = b"" if body is None else json.dumps(body, ensure_ascii=False).encode("utf-8")
        h.send_response(status)
        h.send_header("Content-Type", "application/json")
        h.send_header("Content-Length", str(len(raw)))
        h.send_header("X-Request-Id", "REQ-TEST")
        h.send_header("X-RateLimit-Limit", "10")
        for k, v in (headers or {}).items():
            h.send_header(k, v)
        h.end_headers()
        if raw:
            h.wfile.write(raw)

    def handle(self, h):
        parsed = urllib.parse.urlsplit(h.path)
        path = parsed.path
        query = {k: v[0] for k, v in urllib.parse.parse_qs(parsed.query).items()}
        length = int(h.headers.get("Content-Length") or 0)
        raw = h.rfile.read(length) if length else b""
        ctype = h.headers.get("Content-Type", "")
        body = None
        form = None
        if raw:
            if "json" in ctype:
                body = json.loads(raw.decode("utf-8"))
            else:
                form = {k: v[0] for k, v in urllib.parse.parse_qs(raw.decode("utf-8")).items()}
        auth = h.headers.get("Authorization", "")
        token = auth[7:] if auth.startswith("Bearer ") else None
        with self.lock:
            self.calls.append({"method": h.command, "path": path, "query": query, "body": body, "form": form,
                               "token": token, "account": h.headers.get("X-Tossinvest-Account"),
                               "content_type": ctype})
            action = self._route(h, h.command, path, query, body, form, token)
        # _route가 (status, body, headers) 또는 특수 동작을 돌려준다(잠금 밖에서 보낸다).
        kind = action[0]
        if kind == "send":
            _, status, payload, headers = action
            self.send(h, status, payload, headers)
        elif kind == "drop":
            h.close_connection = True
            try:
                h.connection.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
        elif kind == "stall":
            time.sleep(action[1])
            h.close_connection = True

    def _reply(self, status, body, headers=None):
        return ("send", status, body, headers)

    def _route(self, h, method, path, query, body, form, token):
        if path == "/oauth2/token" and method == "POST":
            return self._token_endpoint(form)
        if self.ip_blocked:
            return self._reply(*err(403, "ip-not-allowed", "허용되지 않은 IP"))
        if token is None:
            return self._reply(*err(401, "edge-blocked", "Authorization 헤더 없음"))
        if token in self.revoked:
            return self._reply(*err(401, "token-revoked", "새 토큰으로 대체됨"))
        if token in self.expired:
            return self._reply(*err(401, "expired-token", "만료"))
        if token != self.current_token:
            return self._reply(*err(401, "invalid-token", "유효하지 않음"))
        if self.force_429 > 0:
            self.force_429 -= 1
            return self._reply(*err(429, "rate-limit-exceeded", "한도 초과"), {"Retry-After": self.retry_after})
        account = h.headers.get("X-Tossinvest-Account")
        needs_account = path in ("/api/v1/holdings", "/api/v1/transactions", "/api/v1/buying-power",
                                 "/api/v1/sellable-quantity", "/api/v1/commissions") or \
            path.startswith("/api/v1/orders") or path.startswith("/api/v1/conditional-orders")
        if needs_account:
            if account is None:
                return self._reply(*err(400, "account-header-required"))
            if not any(str(a["accountSeq"]) == account for a in self.accounts):
                return self._reply(*err(404, "account-not-found"))
        try:
            return self._dispatch(method, path, query, body)
        except _Bad as e:
            return self._reply(*err(e.status, e.code, e.message, e.data))

    def _token_endpoint(self, form):
        if self.ip_blocked:
            return self._reply(403, {"error": "access_denied", "error_description": "IP address not allowed"})
        form = form or {}
        if self.token_edge_blocked:
            return self._reply(*err(403, "edge-blocked", "허용되지 않은 요청"))
        if form.get("grant_type") != "client_credentials":
            return self._reply(400, {"error": "unsupported_grant_type"})
        if form.get("client_id") != self.client_id or form.get("client_secret") != self.client_secret:
            which = "client_secret" if form.get("client_id") == self.client_id else "client_id"
            return self._reply(401, {"error": "invalid_client",
                                     "error_description": "Client authentication failed: " + which})
        token = self._issue()
        return self._reply(200, {"access_token": token, "token_type": "Bearer", "expires_in": self.expires_in})

    # ── 엔드포인트 ────────────────────────────────────────

    def _dispatch(self, method, path, query, body):
        ok = lambda result: self._reply(200, {"result": result})  # noqa: E731
        if method == "GET":
            if path == "/api/v1/accounts":
                return ok(self.accounts)
            if path == "/api/v1/holdings":
                return ok(self._holdings(query.get("symbol")))
            if path == "/api/v1/transactions":
                return ok(self._transactions(query))
            if path == "/api/v1/prices":
                return ok(self._prices(query.get("symbols", "")))
            if path == "/api/v1/orderbook":
                return ok(self._orderbook(query.get("symbol", "")))
            if path == "/api/v1/price-limits":
                return ok(self._price_limits(query.get("symbol", "")))
            if path == "/api/v1/candles":
                return ok(self._candles(query))
            if path == "/api/v1/stocks":
                return ok(self._stocks(query.get("symbols", "")))
            if path == "/api/v1/stocks/all":
                market = query.get("market")
                if market in self.fail_markets:
                    return self._reply(*err(500, "internal-error", "일시 장애"))
                if market not in UNIVERSE:
                    raise _Bad(400, "invalid-request", "market 값이 올바르지 않다", {"field": "market"})
                return ok([{"symbol": s, "name": n, "securityType": t, "isCommonShare": c, "isinCode": "KR" + s}
                           for s, n, t, c in UNIVERSE[market]])
            if path.startswith("/api/v1/stocks/") and path.endswith("/warnings"):
                sym = path.split("/")[4]
                if sym not in STOCKS:
                    raise _Bad(404, "stock-not-found")
                return ok(self.warnings.get(sym, []))
            if path == "/api/v1/exchange-rate":
                if query.get("baseCurrency") not in ("KRW", "USD") or query.get("quoteCurrency") not in ("KRW", "USD"):
                    raise _Bad(400, "invalid-request", "통화가 필요하다")
                return ok({"baseCurrency": query["baseCurrency"], "quoteCurrency": query["quoteCurrency"],
                           "rate": self.fx, "midRate": "1395.00", "basisPoint": "35.84", "rateChangeType": "UP",
                           "validFrom": "2026-11-27T10:30:00+09:00", "validUntil": "2026-11-27T10:31:00+09:00"})
            if path == "/api/v1/market-calendar/KR":
                return ok(self._kr_calendar())
            if path == "/api/v1/market-calendar/US":
                return ok(self._us_calendar())
            if path == "/api/v1/buying-power":
                cur = query.get("currency")
                if cur not in self.buying_power:
                    raise _Bad(400, "invalid-request", "currency가 필요하다", {"field": "currency"})
                return ok({"currency": cur, "cashBuyingPower": self.buying_power[cur]})
            if path == "/api/v1/sellable-quantity":
                sym = query.get("symbol", "")
                if sym in self.sellable:
                    return ok({"sellableQuantity": self.sellable[sym]})
                return ok({"sellableQuantity": _plain(self.held.get(sym, Decimal(0)))})
            if path == "/api/v1/commissions":
                return ok([{"marketCountry": "KR", "commissionRate": "0.00015", "startDate": "2025-01-01", "endDate": None},
                           {"marketCountry": "US", "commissionRate": "0.001", "startDate": None, "endDate": None}])
            if path == "/api/v1/orders":
                return ok(self._list_orders(query))
            if path.startswith("/api/v1/orders/"):
                o = self.orders.get(path.split("/")[4])
                if not o:
                    raise _Bad(404, "order-not-found")
                return ok(o)
            if path == "/api/v1/conditional-orders":
                items = [c for c in self.cond.values()
                         if (query.get("status") == "OPEN") == (c["status"] in ("WATCHING", "PAUSED", "ORDERING", "ORDERED"))]
                return ok({"conditionalOrders": items, "nextCursor": None, "hasNext": bool(self.cond_has_next)})
            if path.startswith("/api/v1/conditional-orders/"):
                c = self.cond.get(path.split("/")[4])
                if not c:
                    raise _Bad(404, "conditional-order-not-found")
                return ok(c)
        if method == "POST":
            if path == "/api/v1/orders":
                return self._create_order(body)
            if path.startswith("/api/v1/orders/") and path.endswith("/modify"):
                return self._modify_order(path.split("/")[4], body)
            if path.startswith("/api/v1/orders/") and path.endswith("/cancel"):
                return self._cancel_order(path.split("/")[4])
            if path == "/api/v1/conditional-orders":
                return self._create_cond(body)
        if method == "DELETE" and path.startswith("/api/v1/conditional-orders/"):
            cid = path.split("/")[4]
            c = self.cond.get(cid)
            if not c:
                raise _Bad(404, "conditional-order-not-found")
            c["status"] = "EXPIRED"
            return ("send", 204, None, None)
        return self._reply(*err(404, "edge-blocked", "지원하지 않는 경로"))

    def _holdings(self, symbol):
        if not self.static_holdings:
            items = []
            for sym, qty in self.held.items():
                if qty <= 0 or sym not in STOCKS:
                    continue
                st = STOCKS[sym]
                price = Decimal(st["price"])
                value = _plain(qty * price)
                items.append({"symbol": sym, "name": st["name"], "marketCountry": "KR" if st["currency"] == "KRW" else "US",
                              "currency": st["currency"], "quantity": _plain(qty), "lastPrice": st["price"],
                              "averagePurchasePrice": st["price"],
                              "marketValue": {"purchaseAmount": value, "amount": value, "amountAfterCost": value},
                              "profitLoss": {"amount": "0", "amountAfterCost": "0", "rate": "0", "rateAfterCost": "0"},
                              "dailyProfitLoss": {"amount": "0", "rate": "0"}, "cost": {"commission": "0", "tax": None}})
            if symbol:
                items = [i for i in items if i["symbol"] == symbol]
            zero = {"krw": "0", "usd": None}
            return {"totalPurchaseAmount": zero, "marketValue": {"amount": zero, "amountAfterCost": zero},
                    "profitLoss": {"amount": zero, "amountAfterCost": zero, "rate": "0", "rateAfterCost": "0"},
                    "dailyProfitLoss": {"amount": zero, "rate": "0"}, "items": items}
        items = [
            {"symbol": "005930", "name": "삼성전자", "marketCountry": "KR", "currency": "KRW", "quantity": "10",
             "lastPrice": "70000", "averagePurchasePrice": "65000",
             "marketValue": {"purchaseAmount": "650000", "amount": "700000", "amountAfterCost": "699000"},
             "profitLoss": {"amount": "50000", "amountAfterCost": "49000", "rate": "0.0769", "rateAfterCost": "0.0754"},
             "dailyProfitLoss": {"amount": "10000", "rate": "0.0145"},
             "cost": {"commission": "100", "tax": None}},
            {"symbol": "AAPL", "name": "애플", "marketCountry": "US", "currency": "USD", "quantity": "3.5",
             "lastPrice": "190.50", "averagePurchasePrice": "180.00",
             "marketValue": {"purchaseAmount": "630.00", "amount": "666.75", "amountAfterCost": "665.00"},
             "profitLoss": {"amount": "36.75", "amountAfterCost": "35.00", "rate": "0.0583", "rateAfterCost": "0.0556"},
             "dailyProfitLoss": {"amount": "-3.50", "rate": "-0.0052"},
             "cost": {"commission": "0.50", "tax": "0"}},
        ]
        if symbol:
            items = [i for i in items if i["symbol"] == symbol]
        return {
            "totalPurchaseAmount": {"krw": "650000", "usd": "630.00"},
            "marketValue": {"amount": {"krw": "700000", "usd": "666.75"}, "amountAfterCost": {"krw": "699000", "usd": "665.00"}},
            "profitLoss": {"amount": {"krw": "50000", "usd": "36.75"}, "amountAfterCost": {"krw": "49000", "usd": "35.00"},
                           "rate": "0.0612", "rateAfterCost": "0.0598"},
            "dailyProfitLoss": {"amount": {"krw": "10000", "usd": "-3.50"}, "rate": "0.0101"},
            "items": items,
        }

    def _transactions(self, query):
        items = [
            {"transactionType": "BUY", "marketCountry": "KR", "currency": "KRW", "symbol": "005930",
             "assetClass": "STOCK", "isinCode": "KR7005930003", "quantity": "10", "filledPrice": "65000",
             "amount": "650000", "commission": "97", "tax": "0", "netAmount": "650097", "exchangeRate": None,
             "settlementDate": "2026-11-20", "settled": True, "transactionTime": "2026-11-20T09:00:00+09:00",
             "isCancellation": False},
            {"transactionType": "DEPOSIT", "marketCountry": "KR", "currency": "KRW", "symbol": None,
             "assetClass": None, "isinCode": None, "quantity": None, "filledPrice": None, "amount": "1000000",
             "commission": "0", "tax": "0", "netAmount": "1000000", "exchangeRate": None,
             "settlementDate": "2026-11-18", "settled": True, "transactionTime": "2026-11-18T10:00:00+09:00",
             "isCancellation": False},
        ]
        types = query.get("transactionTypes")
        if types:
            items = [i for i in items if i["transactionType"] in types.split(",")]
        return {"transactions": items, "nextCursor": None, "hasNext": False}

    def _prices(self, symbols):
        out = []
        for sym in [s for s in symbols.split(",") if s]:
            if sym not in STOCKS:
                raise _Bad(404, "stock-not-found", "종목 없음: " + sym)
            s = STOCKS[sym]
            out.append({"symbol": sym, "timestamp": "2026-11-27T10:30:00+09:00", "lastPrice": s["price"], "currency": s["currency"]})
        return out

    def _orderbook(self, symbol):
        if symbol not in STOCKS:
            raise _Bad(404, "stock-not-found")
        s = STOCKS[symbol]
        base = Decimal(s["price"])
        step = Decimal("100") if s["currency"] == "KRW" else Decimal("0.01")
        return {"timestamp": "2026-11-27T10:30:00+09:00", "currency": s["currency"],
                "asks": [{"price": str(base + step * (i + 1)), "volume": str(100 * (i + 1))} for i in range(5)],
                "bids": [{"price": str(base - step * i), "volume": str(200 * (i + 1))} for i in range(5)]}

    def _price_limits(self, symbol):
        if symbol not in STOCKS:
            raise _Bad(404, "stock-not-found")
        s = STOCKS[symbol]
        if s["currency"] == "USD":
            return {"timestamp": "2026-11-27T10:30:00+09:00", "upperLimitPrice": None, "lowerLimitPrice": None, "currency": "USD"}
        base = Decimal(s["price"])
        return {"timestamp": "2026-11-27T10:30:00+09:00", "upperLimitPrice": str(int(base * Decimal("1.3"))),
                "lowerLimitPrice": str(int(base * Decimal("0.7"))), "currency": "KRW"}

    def _candles(self, query):
        sym = query.get("symbol", "")
        if sym not in STOCKS:
            raise _Bad(404, "stock-not-found")
        if query.get("interval") not in ("1m", "1d"):
            raise _Bad(400, "invalid-request", "interval", {"field": "interval", "allowedValues": ["1m", "1d"]})
        count = int(query.get("count") or 100)
        base = Decimal(STOCKS[sym]["price"])
        out = []
        for i in range(count):
            day = 27 - i if 27 - i >= 1 else 1
            out.append({"timestamp": "2026-11-%02dT00:00:00+09:00" % day, "openPrice": str(base + i), "highPrice": str(base + i + 5),
                        "lowPrice": str(base + i - 5), "closePrice": str(base + i + 1), "volume": str(1000 + i),
                        "currency": STOCKS[sym]["currency"]})
        return {"candles": out, "nextBefore": None}

    def _stocks(self, symbols):
        out = []
        for sym in [s for s in symbols.split(",") if s]:
            s = STOCKS.get(sym)
            if not s:
                continue
            kr = s["currency"] == "KRW"
            out.append({
                "symbol": sym, "name": s["name"], "englishName": sym, "isinCode": "X" + sym, "market": s["market"],
                "securityType": "STOCK", "isCommonShare": True, "status": "ACTIVE", "currency": s["currency"],
                "listDate": None, "delistDate": None, "sharesOutstanding": "1000000", "leverageFactor": None,
                "koreanMarketDetail": ({"liquidationTrading": False, "nxtSupported": True,
                                        "krxTradingSuspended": bool(s.get("suspended")), "nxtTradingSuspended": None}
                                       if kr else None)})
        return out

    def _kr_day(self, date):
        return {"date": date, "integrated": {
            "preMarket": {"startTime": "%sT08:00:00+09:00" % date, "singlePriceAuctionStartTime": None, "endTime": "%sT08:50:00+09:00" % date},
            "regularMarket": {"startTime": "%sT09:00:00+09:00" % date, "singlePriceAuctionStartTime": None, "endTime": "%sT15:30:00+09:00" % date},
            "afterMarket": {"startTime": "%sT15:40:00+09:00" % date, "singlePriceAuctionEndTime": None, "endTime": "%sT20:00:00+09:00" % date}}}

    def _kr_calendar(self):
        return {"today": self._kr_day("2026-11-27"), "previousBusinessDay": self._kr_day("2026-11-26"),
                "nextBusinessDay": {"date": "2026-11-30", "integrated": None}}

    def _us_day(self, date, open_=True):
        if not open_:
            return {"date": date, "dayMarket": None, "preMarket": None, "regularMarket": None, "afterMarket": None}
        return {"date": date,
                "dayMarket": {"startTime": "2026-11-27T10:00:00+09:00", "endTime": "2026-11-27T17:00:00+09:00"},
                "preMarket": {"startTime": "2026-11-27T17:00:00+09:00", "endTime": "2026-11-27T23:30:00+09:00"},
                "regularMarket": {"startTime": "2026-11-27T23:30:00+09:00", "endTime": "2026-11-28T06:00:00+09:00"},
                "afterMarket": {"startTime": "2026-11-28T06:00:00+09:00", "endTime": "2026-11-28T09:00:00+09:00"}}

    def _us_calendar(self):
        return {"today": self._us_day("2026-11-26", False), "previousBusinessDay": self._us_day("2026-11-25"),
                "nextBusinessDay": self._us_day("2026-11-27")}

    # ── 주문 ──────────────────────────────────────────────

    def _list_orders(self, query):
        status = query.get("status")
        if status not in ("OPEN", "CLOSED"):
            raise _Bad(400, "invalid-request", "status가 필요하다", {"field": "status", "allowedValues": ["OPEN", "CLOSED"]})
        open_states = ("PENDING", "PARTIAL_FILLED", "PENDING_CANCEL", "PENDING_REPLACE")
        items = [o for o in self.orders.values()
                 if (o["status"] in open_states and not o.get("_closed")) == (status == "OPEN")]
        if query.get("symbol"):
            items = [o for o in items if o["symbol"] == query["symbol"]]
        return {"orders": items, "nextCursor": "more" if self.closed_has_next and status == "CLOSED" else None,
                "hasNext": bool(self.closed_has_next and status == "CLOSED")}

    def _notional_krw(self, body):
        sym = body.get("symbol")
        s = STOCKS.get(sym)
        if not s:
            raise _Bad(404, "stock-not-found")
        if "orderAmount" in body:
            usd = Decimal(body["orderAmount"])
            return usd * Decimal(self.fx)
        price = Decimal(body["price"]) if body.get("price") else Decimal(s["price"])
        value = price * Decimal(body["quantity"])
        return value * Decimal(self.fx) if s["currency"] == "USD" else value

    def _validate_new(self, body):
        if self.hours_closed:
            raise _Bad(422, "order-hours-closed", "주문 가능 시간이 아니다")
        for key in ("symbol", "side", "orderType"):
            if key not in body:
                raise _Bad(400, "invalid-request", key + " 누락", {"field": key})
        if body["side"] not in ("BUY", "SELL"):
            raise _Bad(400, "invalid-request", "side", {"field": "side", "allowedValues": ["BUY", "SELL"]})
        if body["orderType"] == "LIMIT" and not body.get("price"):
            raise _Bad(400, "invalid-request", "지정가는 price가 필요하다", {"field": "price"})
        if body["orderType"] == "MARKET" and body.get("price"):
            raise _Bad(400, "invalid-request", "시장가는 price를 보낼 수 없다", {"field": "price"})
        if ("quantity" in body) == ("orderAmount" in body):
            raise _Bad(400, "invalid-request", "quantity, orderAmount 중 하나", {"field": "quantity,orderAmount"})
        notional = self._notional_krw(body)
        if notional >= Decimal("3000000000"):
            raise _Bad(422, "max-order-amount-exceeded", "30억 원 초과")
        if notional >= Decimal("100000000") and body.get("confirmHighValueOrder") is not True:
            raise _Bad(400, "confirm-high-value-required", "1억 원 이상은 confirmHighValueOrder가 필요하다")

    @staticmethod
    def _order_amount(body):
        """실제 응답의 orderAmount. 사양은 "금액 기반 US 시장가 매수에만, 그 외 null"이지만 실제 토스는 국내 지정가 수량 주문에도
        수량 × 가격(원화)을 채워 보낸다(2026-11-27 운영에서 본 응답). 지정가 수량 주문은 이렇게 흉내 낸다."""
        if body.get("orderAmount") is not None:
            return body["orderAmount"]
        if body.get("quantity") and body.get("price"):
            return str(Decimal(body["quantity"]) * Decimal(body["price"]))
        return None

    def _new_order(self, body, client_id):
        s = STOCKS[body["symbol"]]
        oid = self.next_id("ORD")
        order = {"orderId": oid, "symbol": body["symbol"], "side": body["side"], "orderType": body["orderType"],
                 "timeInForce": body.get("timeInForce", "DAY"), "status": "PENDING", "price": body.get("price"),
                 "quantity": body.get("quantity", "0"), "orderAmount": self._order_amount(body), "currency": s["currency"],
                 "orderedAt": "2026-11-27T10:31:00+09:00", "canceledAt": None,
                 "execution": {"filledQuantity": "0", "averageFilledPrice": None, "filledAmount": None,
                               "commission": None, "tax": None, "filledAt": None, "settlementDate": None},
                 "_client_order_id": client_id}
        self.orders[oid] = order
        return oid

    def _create_order(self, body):
        if self.in_progress_orders > 0:
            self.in_progress_orders -= 1
            return self._reply(*err(409, "request-in-progress", "처리 중"))
        reply = self._create_order_inner(body or {})
        # 접수는 됐는데 응답이 사라지거나 늦거나 500인 경우(재전송의 멱등성 시험). 접수 시도마다 센다.
        if reply[0] == "send" and reply[1] == 200:
            if self.drop_orders > 0:
                self.drop_orders -= 1
                return ("drop",)
            if self.stall_orders > 0:
                self.stall_orders -= 1
                return ("stall", self.stall_seconds)
            if self.fail_server_orders > 0:
                self.fail_server_orders -= 1
                return self._reply(*err(500, "internal-error", "주문 처리 중 일시 오류"))
        return reply

    def _create_order_inner(self, body):
        client_id = body.get("clientOrderId")
        sent = json.dumps(body, sort_keys=True)
        if client_id and client_id in self.idem:
            stored_body, oid = self.idem[client_id]
            if stored_body != sent:
                return self._reply(*err(422, "idempotency-key-conflict", "내용이 다르다"))
            return self._reply(200, {"result": {"orderId": oid, "clientOrderId": client_id}})
        self._validate_new(body)
        oid = self._new_order(body, client_id)
        if client_id:
            self.idem[client_id] = (sent, oid)
        if self.auto_fill and body.get("quantity"):
            self.fill(oid)
        return self._reply(200, {"result": {"orderId": oid, "clientOrderId": client_id}})

    def _open(self, oid):
        o = self.orders.get(oid)
        if not o:
            raise _Bad(404, "order-not-found")
        if o["status"] == "FILLED":
            raise _Bad(409, "already-filled")
        if o["status"] == "CANCELED":
            raise _Bad(409, "already-canceled")
        if o["status"] == "REPLACED":
            raise _Bad(409, "already-modified")
        return o

    def _modify_order(self, oid, body):
        body = body or {}
        if self.hours_closed:
            raise _Bad(422, "order-hours-closed")
        o = self._open(oid)
        if body.get("orderType") not in ("LIMIT", "MARKET"):
            raise _Bad(400, "invalid-request", "orderType", {"field": "orderType"})
        kr = o["currency"] == "KRW"
        if kr and not body.get("quantity"):
            raise _Bad(400, "invalid-request", "KR은 quantity 필수", {"field": "quantity"})
        if not kr and body.get("quantity"):
            raise _Bad(400, "us-modify-quantity-not-supported")
        o["status"] = "REPLACED"
        new = dict(o, orderId=self.next_id("ORD"), status="PENDING", canceledAt=None,
                   execution={"filledQuantity": "0", "averageFilledPrice": None, "filledAmount": None, "commission": None,
                              "tax": None, "filledAt": None, "settlementDate": None})
        if body.get("price"):
            new["price"] = body["price"]
        if body.get("quantity"):
            new["quantity"] = body["quantity"]
        new["orderType"] = body["orderType"]
        if o.get("orderAmount") is not None and o.get("price"):  # 수량 주문의 금액은 정정한 수량·가격으로 다시
            new["orderAmount"] = self._order_amount({"quantity": new["quantity"], "price": new.get("price")})
        self.orders[new["orderId"]] = new
        return self._reply(200, {"result": {"orderId": new["orderId"]}})

    def _cancel_order(self, oid):
        o = self._open(oid)
        o["status"] = "CANCELED"
        o["canceledAt"] = "2026-11-27T10:40:00+09:00"
        return self._reply(200, {"result": {"orderId": self.next_id("CXL")}})

    def _create_cond(self, body):
        body = body or {}
        client_id = body.get("clientOrderId")
        sent = json.dumps(body, sort_keys=True)
        if client_id and client_id in self.cond_idem:
            stored, cid = self.cond_idem[client_id]
            if stored != sent:
                return self._reply(*err(422, "idempotency-key-conflict"))
            return self._reply(200, {"result": {"conditionalOrderId": cid, "clientOrderId": client_id}})
        for key in ("symbol", "type", "quantity", "orderType", "expireDate", "first"):
            if key not in body:
                raise _Bad(400, "invalid-request", key + " 누락", {"field": key})
        if body["symbol"] not in STOCKS:
            raise _Bad(404, "stock-not-found")
        cid = self.next_id("COND")

        def leg(c):
            return {"type": "STOP", "status": "WATCHING", "orderSide": c["orderSide"], "triggerPrice": c["triggerPrice"],
                    "targetProfitRate": None, "orderPrice": c.get("orderPrice"), "triggeredOrderId": None}

        item = {"conditionalOrderId": cid, "type": body["type"], "status": "WATCHING", "symbol": body["symbol"],
                "market": "KR" if STOCKS[body["symbol"]]["currency"] == "KRW" else "US", "quantity": body["quantity"],
                "orderType": body["orderType"], "expireDate": body["expireDate"], "first": leg(body["first"]),
                "createdAt": "2026-11-27T10:31:00+09:00"}
        if body.get("second"):
            item["second"] = leg(body["second"])
        self.cond[cid] = item
        if client_id:
            self.cond_idem[client_id] = (sent, cid)
        return self._reply(200, {"result": {"conditionalOrderId": cid, "clientOrderId": client_id}})


class _Bad(Exception):
    def __init__(self, status, code, message="", data=None):
        super().__init__(code)
        self.status, self.code, self.message, self.data = status, code, message, data
