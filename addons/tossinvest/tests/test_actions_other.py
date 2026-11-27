import json
import tempfile
import unittest
from decimal import Decimal

from lucia_addon import AddonError

from fake_toss import FakeToss
from toss import book as B
from helpers import Ctx, make_service

ACTION = "fedcba9876543210fedcba9876543210"


class Base(unittest.TestCase):
    def setUp(self):
        self.fake = FakeToss().start()
        self.addCleanup(self.fake.stop)
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.env = make_service(self.fake, self.tmp.name)
        self.svc = self.env.svc
        self.act = self.svc.actions

    def new_order(self, symbol="005930", side="BUY", qty="10", price="70000", otype="LIMIT", track=True):
        """서버에 주문을 만든다. 매수는 루시아가 낸 것처럼 장부에도 올린다(track=False면 내 주문)."""
        body = {"symbol": symbol, "side": side, "orderType": otype, "quantity": qty}
        if price:
            body["price"] = price
        with self.fake.lock:
            oid = self.fake._new_order(body, None)
        if track and side == "BUY":
            usd = symbol in ("AAPL", "NVDA", "KO")
            res = Decimal(qty) * Decimal(price) * (Decimal(self.fake.fx) if usd else 1)
            entry = B.new_order("k" + oid[:20], oid, side, symbol, "USD" if usd else "KRW", qty, price, otype, None, res,
                                self.env.now_box["now"])
            with self.svc.book.txn() as st:
                st["pending"][entry["key"]] = entry
        return oid

    def sends(self, method, prefix):
        return [c for c in self.fake.calls if c["method"] == method and c["path"].startswith(prefix)]

    def network_down_for(self, method, needle, deliver=False, times=None):
        """해당 요청을 보내는 순간 연결 오류를 낸다(deliver면 서버가 처리한 뒤 응답만 잃는다). times번만 낸다. 시도를 센다."""
        http = self.svc.client.http
        real = http.request
        seen = []

        def request(m, url, **kw):
            if m == method and needle in url:
                seen.append(url)
                if times is not None and len(seen) > times:
                    return real(m, url, **kw)
                if deliver:
                    real(m, url, **kw)
                raise AddonError("network", "바깥 서비스에 닿지 못했다: timed out")
            return real(m, url, **kw)

        http.request = request
        return seen


class ModifyTest(Base):
    def test_kr_price_change_defaults_quantity_and_counts_only_the_increase(self):
        oid = self.new_order()
        p = self.act.prepare_modify({"order_id": oid, "price": "71000"}, Ctx())
        self.assertEqual(p.payload, {
            "method": "POST", "path": "/api/v1/orders/%s/modify" % oid, "account": "1", "est_krw": "10000",
            "book": "lucia", "book_krw": "710000", "body": {"orderType": "LIMIT", "quantity": "10", "price": "71000"}})
        text = "\n".join(p.lines)
        self.assertIn("원 주문: 매수 지정가 10주 × 70,000원", text)
        self.assertIn("정정: 지정가 가격 71,000원 수량 10주", text)
        self.assertIn("새 주문 번호가 발급", text)
        self.assertEqual(self.sends("POST", "/api/v1/orders"), [])
        r = self.act.commit("toss.order_modify", p.payload, Ctx(ACTION))
        sent = self.sends("POST", "/api/v1/orders/%s/modify" % oid)[0]
        self.assertEqual(sent["body"], p.payload["body"])  # 정정에는 clientOrderId가 없다
        self.assertEqual(self.fake.orders[oid]["status"], "REPLACED")
        new_id = r.data["orderId"]
        self.assertNotEqual(new_id, oid)
        self.assertIn(new_id, r.text)
        self.assertEqual(self.fake.orders[new_id]["price"], "71000")
        self.assertEqual(self.svc.ledger.total_today(), Decimal(10000))

    def test_decrease_adds_nothing_to_ledger(self):
        oid = self.new_order()
        p = self.act.prepare_modify({"order_id": oid, "price": "60000"}, Ctx())
        self.assertEqual(p.payload["est_krw"], "0")

    def test_limits_apply_to_the_new_amount(self):
        oid = self.new_order()
        self.env.settings["max_order_krw"] = "700000"
        with self.assertRaises(AddonError) as cm:
            self.act.prepare_modify({"order_id": oid, "price": "71000"}, Ctx())
        self.assertEqual(cm.exception.code, "limit_exceeded")

    def test_us_modify_is_price_only(self):
        oid = self.new_order("AAPL", qty="2", price="190")
        self.env.settings["max_order_krw"] = "5000000"
        with self.assertRaises(AddonError) as cm:
            self.act.prepare_modify({"order_id": oid, "price": "191", "quantity": "3"}, Ctx())
        self.assertEqual(cm.exception.code, "bad_params")
        p = self.act.prepare_modify({"order_id": oid, "price": "191"}, Ctx())
        self.assertEqual(p.payload["body"], {"orderType": "LIMIT", "price": "191"})
        self.assertEqual(p.payload["est_krw"], "2800")  # 늘어난 2주 × $1 × 1,400
        self.act.commit("toss.order_modify", p.payload, Ctx(ACTION))

    def test_not_open_orders_are_refused(self):
        oid = self.new_order()
        self.fake.orders[oid]["status"] = "FILLED"
        with self.assertRaises(AddonError) as cm:
            self.act.prepare_modify({"order_id": oid, "price": "71000"}, Ctx())
        self.assertEqual(cm.exception.code, "order_not_open")
        with self.assertRaises(AddonError) as cm:
            self.act.prepare_modify({"order_id": "NOPE_ID", "price": "71000"}, Ctx())
        self.assertEqual(cm.exception.code, "order_not_found")

    def test_market_modify_needs_setting_and_forbids_price(self):
        oid = self.new_order()
        with self.assertRaises(AddonError) as cm:
            self.act.prepare_modify({"order_id": oid, "order_type": "MARKET"}, Ctx())
        self.assertEqual(cm.exception.code, "market_order_not_allowed")
        self.env.settings["allow_market_orders"] = True
        with self.assertRaises(AddonError):
            self.act.prepare_modify({"order_id": oid, "order_type": "MARKET", "price": "1"}, Ctx())
        p = self.act.prepare_modify({"order_id": oid, "order_type": "MARKET"}, Ctx())
        self.assertEqual(p.payload["body"], {"orderType": "MARKET", "quantity": "10"})

    def test_partial_fill_needs_explicit_quantity(self):
        oid = self.new_order()
        self.fake.orders[oid]["status"] = "PARTIAL_FILLED"
        with self.assertRaises(AddonError):
            self.act.prepare_modify({"order_id": oid, "price": "71000"}, Ctx())
        p = self.act.prepare_modify({"order_id": oid, "price": "71000", "quantity": "6"}, Ctx())
        self.assertEqual(p.payload["body"]["quantity"], "6")

    def test_modify_flag_is_refused_at_commit_when_high_value_was_switched_off(self):
        self.env.settings.update(max_order_krw="500000000", daily_max_krw="500000000", allow_high_value=True)
        oid = self.new_order(qty="1357", price="70000")  # 94,990,000원
        p = self.act.prepare_modify({"order_id": oid, "price": "70100"}, Ctx())  # 95,125,700원: 9천만 원 이상
        self.assertIs(p.payload["body"]["confirmHighValueOrder"], True)
        self.assertEqual(p.payload["est_krw"], "135700")  # 하루 장부에는 늘어난 만큼뿐이라 한도 확인으로는 걸리지 않는다
        self.env.settings["allow_high_value"] = False
        with self.assertRaises(AddonError) as cm:
            self.act.commit("toss.order_modify", p.payload, Ctx(ACTION))
        self.assertEqual(cm.exception.code, "high_value_refused")
        self.assertEqual(self.sends("POST", "/api/v1/orders/%s/modify" % oid), [])

    def test_modify_is_never_resent(self):
        oid = self.new_order()
        p = self.act.prepare_modify({"order_id": oid, "price": "71000"}, Ctx())
        seen = self.network_down_for("POST", "/modify", deliver=True)
        with self.assertRaises(AddonError) as cm:
            self.act.commit("toss.order_modify", p.payload, Ctx(ACTION))
        self.assertEqual(cm.exception.code, "unknown_result")
        self.assertIn("toss.orders", cm.exception.message)
        self.assertEqual(len(seen), 1)
        self.assertEqual(self.svc.ledger.total_today(), Decimal(0))

    def test_modify_payload_cannot_be_used_by_cancel_tool(self):
        oid = self.new_order()
        p = self.act.prepare_modify({"order_id": oid, "price": "71000"}, Ctx())
        with self.assertRaises(AddonError) as cm:
            self.act.commit("toss.order_cancel", p.payload, Ctx(ACTION))
        self.assertEqual(cm.exception.code, "bad_payload")


class CancelTest(Base):
    def test_cancel_flow(self):
        oid = self.new_order()
        p = self.act.prepare_cancel({"order_id": oid}, Ctx())
        self.assertEqual(p.payload, {"method": "POST", "path": "/api/v1/orders/%s/cancel" % oid, "account": "1",
                                     "est_krw": "0", "book": "lucia", "book_krw": "0", "body": {}})
        self.assertIn("매수 지정가 10주 × 70,000원", "\n".join(p.lines))
        r = self.act.commit("toss.order_cancel", p.payload, Ctx(ACTION))
        self.assertEqual(self.fake.orders[oid]["status"], "CANCELED")
        self.assertIn("취소를 요청했다", r.text)
        self.assertEqual(self.sends("POST", "/api/v1/orders/%s/cancel" % oid)[0]["body"], {})
        self.assertEqual(self.svc.ledger.total_today(), Decimal(0))
        self.assertIsNotNone(self.svc.ledger.find(ACTION))  # 금액은 0이어도 실행 기록은 남긴다

    def test_cancel_works_even_when_limits_are_exhausted(self):
        oid = self.new_order()
        self.svc.ledger.record("x", "order_place", "005930", "999999999")
        self.env.settings["markets"] = "US"
        p = self.act.prepare_cancel({"order_id": oid}, Ctx())  # 취소는 위험을 줄이는 동작이라 한도·시장 설정을 보지 않는다
        self.act.commit("toss.order_cancel", p.payload, Ctx(ACTION))

    def test_already_closed_is_refused_at_prepare(self):
        oid = self.new_order()
        self.fake.orders[oid]["status"] = "CANCELED"
        with self.assertRaises(AddonError) as cm:
            self.act.prepare_cancel({"order_id": oid}, Ctx())
        self.assertEqual(cm.exception.code, "order_not_open")

    def test_filled_between_prepare_and_commit(self):
        oid = self.new_order()
        p = self.act.prepare_cancel({"order_id": oid}, Ctx())
        self.fake.orders[oid]["status"] = "FILLED"
        with self.assertRaises(AddonError) as cm:
            self.act.commit("toss.order_cancel", p.payload, Ctx(ACTION))
        self.assertEqual(cm.exception.code, "already_filled")
        self.assertEqual(len(self.sends("POST", "/api/v1/orders/%s/cancel" % oid)), 1)

    def test_cancel_is_never_resent(self):
        oid = self.new_order()
        p = self.act.prepare_cancel({"order_id": oid}, Ctx())
        seen = self.network_down_for("POST", "/cancel")
        with self.assertRaises(AddonError) as cm:
            self.act.commit("toss.order_cancel", p.payload, Ctx(ACTION))
        self.assertEqual(cm.exception.code, "unknown_result")
        self.assertEqual(len(seen), 1)

    def test_bad_order_id(self):
        for bad in ("", "bad id", "a/b", "x" * 300):
            with self.assertRaises(AddonError):
                self.act.prepare_cancel({"order_id": bad}, Ctx())


class ConditionalTest(Base):
    def params(self, **kw):
        base = {"symbol": "005930", "type": "SINGLE", "quantity": "10", "order_type": "LIMIT", "expire_date": "2026-12-31",
                "first": {"side": "BUY", "trigger_price": "68000", "order_price": "68100"}}
        base.update(kw)
        return base

    def prepare(self, **kw):
        return self.act.prepare_conditional_place(self.params(**kw), Ctx())

    def refused(self, code, **kw):
        with self.assertRaises(AddonError) as cm:
            self.prepare(**kw)
        self.assertEqual(cm.exception.code, code, cm.exception.message)

    def test_single_flow(self):
        p = self.prepare()
        self.assertEqual(p.payload, {
            "method": "POST", "path": "/api/v1/conditional-orders", "account": "1", "est_krw": "681000",
            "book": "lucia", "book_krw": "681000", "body": {"symbol": "005930", "type": "SINGLE", "quantity": "10", "orderType": "LIMIT", "expireDate": "2026-12-31",
                     "first": {"orderSide": "BUY", "triggerPrice": "68000", "orderPrice": "68100"}}})
        text = "\n".join(p.lines)
        self.assertIn("SINGLE 조건 주문: 10주 · 지정가 · 만료 2026-12-31", text)
        self.assertIn("조건1: 가격이 68,000원에 닿으면 매수 주문가 68,100원", text)
        self.assertIn("현재가: 70,000원", text)
        self.assertIn("사람 확인 없이 주문이 나간다", text)
        r = self.act.commit("toss.conditional_order_place", p.payload, Ctx(ACTION))
        sent = self.sends("POST", "/api/v1/conditional-orders")[0]["body"]
        self.assertEqual(sent["clientOrderId"], ACTION)
        self.assertEqual(sent["first"]["orderSide"], "BUY")
        cid = r.data["conditionalOrderId"]
        self.assertIn(cid, r.text)
        self.assertIn(cid, self.fake.cond)
        self.assertEqual(self.svc.ledger.total_today(), Decimal(681000))

    def test_oco_and_oto_rules(self):
        sell = lambda trig, op: {"side": "SELL", "trigger_price": trig, "order_price": op}  # noqa: E731
        p = self.prepare(type="OCO", first=sell("75000", "74900"), second=sell("65000", "64900"), from_owner=True)
        self.assertEqual(p.payload["body"]["second"], {"orderSide": "SELL", "triggerPrice": "65000", "orderPrice": "64900"})
        self.assertEqual(p.payload["est_krw"], "749000")  # 한 조건 기준(큰 쪽)
        self.refused("bad_params", type="OCO", first=sell("69000", "68900"), second=sell("65000", "64900"))  # first <= 현재가
        self.refused("bad_params", type="OCO", first=sell("75000", "74900"), second=sell("71000", "70900"))  # second >= 현재가
        self.refused("bad_params", type="OCO", first={"side": "BUY", "trigger_price": "75000", "order_price": "74900"},
                     second=sell("65000", "64900"))
        self.refused("bad_params", type="OCO", first=sell("75000", None), second=sell("65000", None), order_type="MARKET")
        oto = self.prepare(type="OTO", first={"side": "BUY", "trigger_price": "68000", "order_price": "68100"},
                           second=sell("75000", "74900"))
        self.assertEqual(oto.payload["body"]["type"], "OTO")
        self.refused("bad_params", type="OTO", first=sell("75000", "74900"), second=sell("65000", "64900"))
        self.refused("bad_params", type="OTO")  # second 없음
        self.refused("bad_params", second=sell("75000", "74900"))  # SINGLE에 second

    def test_market_single(self):
        mk = {"side": "SELL", "trigger_price": "75000"}
        self.refused("market_order_not_allowed", order_type="MARKET", first=mk)
        self.env.settings["allow_market_orders"] = True
        p = self.prepare(order_type="MARKET", first=mk, from_owner=True)
        self.assertEqual(p.payload["body"]["first"], {"orderSide": "SELL", "triggerPrice": "75000"})
        self.assertEqual(p.payload["est_krw"], "750000")  # 감시가 기준 추정
        self.refused("bad_params", order_type="MARKET", first={"side": "SELL", "trigger_price": "75000", "order_price": "74900"})

    def test_validation(self):
        self.refused("bad_params", expire_date="2025-01-01")
        self.refused("bad_params", expire_date="2027-12-31")  # 1년 넘음
        self.refused("bad_params", expire_date=None)
        self.refused("bad_params", expire_date="2026/12/31")
        self.refused("bad_params", quantity="1.5")
        self.refused("bad_params", quantity=None)
        self.refused("bad_params", first=None)
        self.refused("bad_params", first={"side": "BUY", "trigger_price": 68000.5, "order_price": "1"})
        self.refused("bad_params", first={"side": "BUY", "trigger_price": "68000"})  # LIMIT인데 order_price 없음
        self.refused("bad_params", type="TRIPLE")
        self.refused("stock_not_found", symbol="ZZZZ")
        self.prepare(expire_date="2027-11-27")  # 정확히 1년은 된다

    def test_limits(self):
        self.refused("limit_exceeded", quantity="20")  # 1,362,000원
        self.env.settings["markets"] = "US"
        self.refused("market_not_allowed")

    def test_worst_case_payload_size(self):
        self.fake.buying_power["KRW"] = "100000000000"
        self.env.settings.update(max_order_krw="500000000", daily_max_krw="500000000", allow_high_value=True)
        long = "1234567.12345678"
        p = self.prepare(type="OTO", quantity="123", symbol="0101N0", expire_date="2027-11-27",
                         first={"side": "BUY", "trigger_price": long, "order_price": long},
                         second={"side": "SELL", "trigger_price": long, "order_price": long})
        self.assertLessEqual(len(json.dumps(p.payload, indent=2, ensure_ascii=False)), 1200)
        # 고액 플래그까지 붙은 가장 긴 꼴
        big = self.prepare(type="OTO", quantity="123", symbol="0101N0", expire_date="2027-11-27",
                           first={"side": "BUY", "trigger_price": "1000000", "order_price": "1000000"},
                           second={"side": "SELL", "trigger_price": "1000000", "order_price": "1000000"})
        self.assertIs(big.payload["body"]["confirmHighValueOrder"], True)
        self.assertLessEqual(len(json.dumps(big.payload, indent=2, ensure_ascii=False)), 1200)

    def test_lost_response_is_resent_idempotently(self):
        p = self.prepare()
        seen = self.network_down_for("POST", "/conditional-orders", deliver=True, times=1)
        r = self.act.commit("toss.conditional_order_place", p.payload, Ctx(ACTION))  # 첫 응답은 잃고, 다시 보내 같은 결과를 받는다
        self.assertEqual(len(seen), 2)
        self.assertEqual(len(self.fake.cond), 1)
        self.assertEqual(list(self.fake.cond), [r.data["conditionalOrderId"]])
        self.assertEqual(self.svc.ledger.total_today(), Decimal(681000))

    def test_lost_responses_twice_is_unknown_result(self):
        p = self.prepare()
        seen = self.network_down_for("POST", "/conditional-orders", deliver=True)
        with self.assertRaises(AddonError) as cm:
            self.act.commit("toss.conditional_order_place", p.payload, Ctx(ACTION))
        self.assertEqual(cm.exception.code, "unknown_result")
        self.assertIn("toss.conditional_orders", cm.exception.message)
        self.assertEqual(len(seen), 2)  # 처음 + 한 번 다시
        self.assertEqual(len(self.fake.cond), 1)  # 서버에는 하나뿐
        self.assertEqual(self.svc.ledger.total_today(), Decimal(0))

    def test_cancel_flow(self):
        r = self.act.commit("toss.conditional_order_place", self.prepare().payload, Ctx("a" * 32))
        cid = r.data["conditionalOrderId"]
        p = self.act.prepare_conditional_cancel({"conditional_order_id": cid}, Ctx())
        self.assertEqual(p.payload, {"method": "DELETE", "path": "/api/v1/conditional-orders/%s" % cid, "account": "1",
                                     "est_krw": "0", "book": "lucia", "book_krw": "0", "body": None})
        self.assertIn(cid, "\n".join(p.lines))
        out = self.act.commit("toss.conditional_order_cancel", p.payload, Ctx(ACTION))
        self.assertIn("취소했다", out.text)
        self.assertEqual(self.fake.cond[cid]["status"], "EXPIRED")
        self.assertEqual(self.sends("DELETE", "/api/v1/conditional-orders/")[0]["body"], None)

    def test_cancel_unknown_and_closed(self):
        with self.assertRaises(AddonError) as cm:
            self.act.prepare_conditional_cancel({"conditional_order_id": "NOPE"}, Ctx())
        self.assertEqual(cm.exception.code, "conditional_order_not_found")
        r = self.act.commit("toss.conditional_order_place", self.prepare().payload, Ctx("a" * 32))
        cid = r.data["conditionalOrderId"]
        self.fake.cond[cid]["status"] = "COMPLETED"
        with self.assertRaises(AddonError) as cm:
            self.act.prepare_conditional_cancel({"conditional_order_id": cid}, Ctx())
        self.assertEqual(cm.exception.code, "order_not_open")

    def test_conditional_cancel_is_never_resent(self):
        r = self.act.commit("toss.conditional_order_place", self.prepare().payload, Ctx("a" * 32))
        p = self.act.prepare_conditional_cancel({"conditional_order_id": r.data["conditionalOrderId"]}, Ctx())
        seen = self.network_down_for("DELETE", "/conditional-orders/")
        with self.assertRaises(AddonError) as cm:
            self.act.commit("toss.conditional_order_cancel", p.payload, Ctx(ACTION))
        self.assertEqual(cm.exception.code, "unknown_result")
        self.assertEqual(len(seen), 1)


if __name__ == "__main__":
    unittest.main()
