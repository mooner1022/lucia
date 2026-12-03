import json
import tempfile
import unittest

from lucia_addon import AddonError

from fake_toss import FakeToss
from helpers import make_service


class ReadToolsTest(unittest.TestCase):
    def setUp(self):
        self.fake = FakeToss().start()
        self.addCleanup(self.fake.stop)
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.env = make_service(self.fake, self.tmp.name)
        self.svc = self.env.svc

    def check(self, result, limit=6000):
        self.assertLessEqual(len(result.text), limit)
        json.dumps(result.data, ensure_ascii=False)  # JSON으로 직렬화되는 값만
        return result.text

    def test_accounts_masks_number(self):
        r = self.svc.accounts({})
        text = self.check(r)
        self.assertIn("accountSeq 1", text)
        self.assertIn("BROKERAGE", text)
        self.assertNotIn("123-45-678901", text + json.dumps(r.data))
        self.assertIn("8901", text)
        self.assertTrue(r.data[0]["selected"])

    def test_holdings_text_and_data(self):
        r = self.svc.holdings({})
        text = self.check(r)
        self.assertIn("보유 2종목", text)
        self.assertIn("삼성전자(005930) 10주", text)
        self.assertIn("평균 65,000원", text)
        self.assertIn("현재 70,000원", text)
        self.assertIn("손익 +50,000원(+7.69%)", text)
        self.assertIn("애플(AAPL) 3.5주", text)
        self.assertIn("$190.50", text)
        self.assertIn("-$3.50(-0.52%)", text)
        self.assertIn("평가금액 700,000원 + $666.75", text)
        self.assertEqual(r.data["items"][0]["symbol"], "005930")
        self.assertEqual(r.data["items"][1]["lastPrice"], "190.50")  # 금액은 글 그대로
        call = self.fake.calls_to("GET", "/api/v1/holdings")[0]
        self.assertEqual(call["account"], "1")

    def test_holdings_symbol_filter(self):
        r = self.svc.holdings({"symbol": "aapl"})
        self.assertEqual(self.fake.calls_to("GET", "/api/v1/holdings")[0]["query"], {"symbol": "AAPL"})
        self.assertEqual(len(r.data["items"]), 1)

    def test_holdings_is_clipped_to_6kb(self):
        base = self.fake._holdings(None)
        items = [dict(base["items"][0], symbol="%06d" % i, name="종목%d" % i) for i in range(300)]
        self.fake._holdings = lambda symbol: dict(base, items=items)
        r = self.svc.holdings({})
        text = self.check(r)
        self.assertIn("생략", text)
        self.assertEqual(len(r.data["items"]), 300)

    def test_buying_power_with_symbol(self):
        r = self.svc.buying_power({"symbol": "005930", "quantity": "10", "price": "70000"})
        text = self.check(r)
        self.assertIn("주문 가능 금액(현금 기준) 5,000,000원", text)
        self.assertNotIn("$1,000.00", text)  # 종목의 통화(KRW)만
        self.assertIn("삼성전자(005930) 판매 가능 수량 10주", text)
        self.assertIn("수수료율 0.015%", text)
        self.assertIn("약 105원", text)
        self.assertEqual(r.data["buyingPower"], {"KRW": "5000000"})
        q = self.fake.calls_to("GET", "/api/v1/buying-power")[0]["query"]
        self.assertEqual(q, {"currency": "KRW"})  # currency는 필수 파라미터

    def test_buying_power_both_currencies(self):
        text = self.check(self.svc.buying_power({}))
        self.assertIn("5,000,000원", text)
        self.assertIn("$1,000.00", text)

    def test_quote_lines_names_and_orderbook(self):
        r = self.svc.quote({"symbols": ["005930", "aapl"], "orderbook_symbol": "005930"})
        text = self.check(r)
        self.assertIn("005930 70,000원", text)  # 종목 캐시가 없으면 코드만
        self.assertIn("AAPL $190.50", text)
        self.assertIn("매도5 70,500원 × 500", text)
        self.assertIn("매수1 70,000원 × 200", text)
        self.assertEqual(self.fake.calls_to("GET", "/api/v1/prices")[0]["query"], {"symbols": "005930,AAPL"})
        self.assertEqual(r.data["prices"][0]["symbol"], "005930")

    def test_quote_rejects_empty_and_bad_symbols(self):
        with self.assertRaises(AddonError):
            self.svc.quote({})
        with self.assertRaises(AddonError):
            self.svc.quote({"symbols": ["bad symbol!"]})
        with self.assertRaises(AddonError):
            self.svc.quote({"symbols": ["%06d" % i for i in range(201)]})

    def test_quote_uses_cached_names_after_search(self):
        self.svc.stock_search({"query": "삼성"})
        text = self.svc.quote({"symbols": "005930,AAPL"}).text
        self.assertIn("삼성전자(005930) 70,000원", text)

    def test_candles(self):
        r = self.svc.candles({"symbol": "005930", "count": 5})
        text = self.check(r)
        self.assertIn("일봉 5개", text)
        self.assertIn("마지막 종가 70,001원", text)
        self.assertIn("11-27 시70,000", text)
        self.assertEqual(len(r.data["candles"]), 5)
        self.assertEqual(r.data["candles"][0][4], "70001")
        q = self.fake.calls_to("GET", "/api/v1/candles")[0]["query"]
        self.assertEqual(q, {"symbol": "005930", "interval": "1d", "count": "5"})

    def test_candles_clip_and_bad_interval(self):
        r = self.svc.candles({"symbol": "005930", "count": 200})
        text = self.check(r)
        self.assertIn("전체 200개는 data에 있다", text)
        self.assertLess(len(json.dumps(r.data)), 64 * 1024)
        with self.assertRaises(AddonError):
            self.svc.candles({"symbol": "005930", "interval": "5m"})
        with self.assertRaises(AddonError):
            self.svc.candles({"symbol": "005930", "count": 500})

    def test_market(self):
        r = self.svc.market({})
        text = self.check(r)
        self.assertIn("환율 1 USD = 1,400원", text)
        self.assertIn("매매기준율 1,395원", text)
        self.assertIn("국내 장", text)
        self.assertIn("정규 09:00–15:30", text)
        self.assertIn("다음 영업일 2026-11-30: 휴장", text)
        self.assertIn("미국 장", text)
        self.assertIn("오늘 2026-11-26: 휴장", text)
        q = self.fake.calls_to("GET", "/api/v1/exchange-rate")[0]["query"]
        self.assertEqual(q, {"baseCurrency": "USD", "quoteCurrency": "KRW"})

    def test_market_only_calendar(self):
        self.svc.market({"exchange_rate": False, "calendar": "KR", "date": "2026-11-27"})
        self.assertEqual(self.fake.calls_to("GET", "/api/v1/exchange-rate"), [])
        self.assertEqual(self.fake.calls_to("GET", "/api/v1/market-calendar/US"), [])
        self.assertEqual(self.fake.calls_to("GET", "/api/v1/market-calendar/KR")[0]["query"], {"date": "2026-11-27"})

    def test_orders_open_and_detail(self):
        self.fake.hours_closed = False
        body = {"symbol": "005930", "side": "BUY", "orderType": "LIMIT", "quantity": "10", "price": "70000"}
        with self.fake.lock:
            oid = self.fake._new_order(body, None)
        r = self.svc.orders({})
        text = self.check(r)
        self.assertIn(oid, text)  # 정정·취소에 쓸 수 있게 전체 주문 번호
        self.assertIn("005930 매수 지정가 10주 @70,000원", text)
        self.assertIn("체결 대기", text)
        # 실제 토스는 국내 지정가에도 orderAmount(원화)를 채운다: 달러로 찍지 않는다(2026-11-27 운영 보고 "$153,010.00")
        self.assertIsNotNone(self.fake.orders[oid]["orderAmount"])
        self.assertNotIn("$", text)
        self.assertEqual(self.fake.calls_to("GET", "/api/v1/orders")[0]["query"], {"status": "OPEN"})
        d = self.svc.orders({"order_id": oid})
        self.assertIn(oid, d.text)
        self.assertEqual(d.data["symbol"], "005930")

    def test_amount_order_shows_its_amount_in_dollars(self):
        self.fake.hours_closed = False
        body = {"symbol": "AAPL", "side": "BUY", "orderType": "MARKET", "orderAmount": "300"}
        with self.fake.lock:
            self.fake._new_order(body, None)
        text = self.check(self.svc.orders({}))
        self.assertIn("$300.00어치", text)

    def test_orders_closed_paging_params(self):
        self.svc.orders({"status": "closed", "limit": 50, "cursor": "abc", "from": "2026-11-01"})
        q = self.fake.calls_to("GET", "/api/v1/orders")[0]["query"]
        self.assertEqual(q, {"status": "CLOSED", "limit": "50", "cursor": "abc", "from": "2026-11-01"})

    def test_orders_bad_params(self):
        for params in ({"status": "ALL"}, {"order_id": "bad id!"}, {"from": "11/01"}):
            with self.assertRaises(AddonError, msg=str(params)):
                self.svc.orders(params)

    def test_transactions(self):
        r = self.svc.transactions({"types": ["BUY"], "limit": 10})
        text = self.check(r)
        self.assertIn("매수 005930 10주 @65,000원", text)
        self.assertIn("결제 완료", text)
        q = self.fake.calls_to("GET", "/api/v1/transactions")[0]["query"]
        self.assertEqual(q, {"limit": "10", "transactionTypes": "BUY"})
        with self.assertRaises(AddonError):
            self.svc.transactions({"types": ["NOPE"]})

    def test_conditional_orders_list(self):
        cid = "COND_1"
        self.fake.cond[cid] = {
            "conditionalOrderId": cid, "type": "OCO", "status": "WATCHING", "symbol": "005930", "market": "KR",
            "quantity": "10", "orderType": "LIMIT", "expireDate": "2026-12-31", "createdAt": "2026-11-27T09:00:00+09:00",
            "first": {"type": "STOP", "status": "WATCHING", "orderSide": "SELL", "triggerPrice": "75000",
                      "targetProfitRate": None, "orderPrice": "74900", "triggeredOrderId": None},
            "second": {"type": "STOP", "status": "WATCHING", "orderSide": "SELL", "triggerPrice": "65000",
                       "targetProfitRate": None, "orderPrice": "64900", "triggeredOrderId": None}}
        text = self.check(self.svc.conditional_orders({}))
        self.assertIn("COND_1", text)
        self.assertIn("OCO 10주 지정가", text)
        self.assertIn("1)매도 감시가 75,000원 → 주문가 74,900원 [감시 중]", text)
        self.assertIn("만료 2026-12-31", text)
        self.assertEqual(self.fake.calls_to("GET", "/api/v1/conditional-orders")[0]["query"]["status"], "OPEN")

    def test_account_setting_is_used_as_header(self):
        self.env.settings["account_seq"] = "1"
        self.svc.holdings({})
        self.assertEqual(self.fake.calls_to("GET", "/api/v1/accounts"), [])  # 설정이 있으면 목록을 부르지 않는다
        self.assertEqual(self.fake.calls_to("GET", "/api/v1/holdings")[0]["account"], "1")

    def test_ip_block_surfaces_as_error(self):
        self.fake.ip_blocked = True
        with self.assertRaises(AddonError) as cm:
            self.svc.holdings({})
        self.assertEqual(cm.exception.code, "ip_not_allowed")
        self.assertEqual(self.env.status.last[0], "failing")


if __name__ == "__main__":
    unittest.main()
