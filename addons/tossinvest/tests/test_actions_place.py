import json
import tempfile
import unittest
from decimal import Decimal

from lucia_addon import AddonError, Proposal

from fake_toss import FakeToss
from helpers import Ctx, make_service

ACTION = "0123456789abcdef0123456789abcdef"  # 데몬의 승인 id: uuid simple(32자)


class PlaceBase(unittest.TestCase):
    def setUp(self):
        self.fake = FakeToss().start()
        self.addCleanup(self.fake.stop)
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.env = make_service(self.fake, self.tmp.name)
        self.svc = self.env.svc
        self.act = self.svc.actions

    def prepare(self, **params):
        base = {"symbol": "005930", "side": "BUY", "order_type": "LIMIT", "quantity": "10", "price": "70000"}
        base.update(params)
        return self.act.prepare_place(base, Ctx())

    def refused(self, code, **params):
        with self.assertRaises(AddonError) as cm:
            self.prepare(**params)
        self.assertEqual(cm.exception.code, code, cm.exception.message)
        return cm.exception

    def commit(self, proposal, action=ACTION, tool="toss.order_place"):
        return self.act.commit(tool, proposal.payload, Ctx(action))

    def posts(self, prefix="/api/v1/orders"):
        return [c for c in self.fake.calls if c["method"] == "POST" and c["path"].startswith(prefix)]


class PrepareTest(PlaceBase):
    def test_happy_path_card(self):
        p = self.prepare()
        self.assertIsInstance(p, Proposal)
        self.assertEqual(p.title, "삼성전자(005930) 매수 10주 지정가 70,000원")
        self.assertEqual(p.payload, {
            "method": "POST", "path": "/api/v1/orders", "account": "1", "est_krw": "700000", "book": "lucia",
            "book_krw": "700105", "body": {"symbol": "005930", "side": "BUY", "orderType": "LIMIT", "quantity": "10", "price": "70000"}})
        text = "\n".join(p.lines)
        self.assertIn("삼성전자(005930) · KOSPI", text)
        self.assertIn("매수 지정가 10주 × 70,000원", text)
        self.assertIn("예상 금액: 700,000원", text)
        self.assertIn("한 건 1,000,000원 이하 · 오늘 0원 + 이번 700,000원 = 700,000원 (하루 상한 3,000,000원)", text)
        self.assertIn("가격 범위: 하한 49,000원 ~ 상한 91,000원", text)
        self.assertIn("주문 가능 금액: 5,000,000원", text)
        self.assertIn("수수료 추정: 약 105원", text)
        self.assertLessEqual(len(p.lines), 12)
        self.assertLessEqual(len(json.dumps(p.payload, indent=2, ensure_ascii=False)), 1200)
        # payload는 요청 그대로: clientOrderId와 확인 플래그는 없다
        self.assertNotIn("clientOrderId", p.payload["body"])
        self.assertNotIn("confirmHighValueOrder", p.payload["body"])

    def test_prepare_has_no_side_effects(self):
        self.prepare()
        self.assertEqual(self.posts(), [])
        self.assertEqual(self.svc.ledger.total_today(), Decimal(0))

    def test_warning_is_shown(self):
        p = self.prepare(symbol="035720", price="50000")
        self.assertIn("유의: KRX 단기과열", "\n".join(p.lines))

    def test_limits_per_order_and_daily(self):
        self.refused("limit_exceeded", quantity="15")  # 1,050,000원 > 1,000,000원
        self.prepare(quantity="14")  # 980,000원은 된다
        self.svc.ledger.record("a1", "order_place", "005930", "2500000")
        e = self.refused("daily_limit_exceeded")  # 2,500,000 + 700,000 > 3,000,000
        self.assertIn("2,500,000원", e.message)
        self.prepare(quantity="7")  # 2,500,000 + 490,000 <= 3,000,000

    def test_boundary_equal_to_limit_is_allowed(self):
        self.env.settings["max_order_krw"] = "700000"
        self.prepare()
        self.env.settings["max_order_krw"] = "699999"
        self.refused("limit_exceeded")

    def test_zero_limit_refuses_everything(self):
        self.env.settings["max_order_krw"] = "0"
        self.refused("limit_exceeded")

    def test_allowed_markets(self):
        self.env.settings["markets"] = "KR"
        self.refused("market_not_allowed", symbol="AAPL", price="190.50", quantity="1")
        self.prepare()
        self.env.settings["markets"] = "US"
        self.refused("market_not_allowed")
        p = self.prepare(symbol="AAPL", price="190.50", quantity="1")
        self.assertEqual(p.payload["body"]["symbol"], "AAPL")

    def test_us_amount_is_converted_to_krw(self):
        self.fake.buying_power["USD"] = "5000"
        self.env.settings["max_order_krw"] = "5000000"
        p = self.prepare(symbol="AAPL", price="190.50", quantity="10")
        self.assertEqual(p.payload["est_krw"], "2667000")  # 1,905.00 × 1,400
        text = "\n".join(p.lines)
        self.assertIn("$1,905.00 ≈ 2,667,000원", text)
        self.assertIn("주문 가능 금액: $5,000.00", text)
        self.assertEqual(p.payload["body"]["price"], "190.5")
        self.assertIn("수수료 추정: 약 $1.91", text)

    def test_us_buy_needs_dollars_no_auto_fx(self):
        self.env.settings["max_order_krw"] = "50000000"
        self.env.settings["daily_max_krw"] = "50000000"
        e = self.refused("insufficient_buying_power", symbol="AAPL", price="190.50", quantity="10")  # $1,905 > $1,000
        self.assertIn("$1,000.00", e.message)

    def test_market_orders_need_the_setting(self):
        e = self.refused("market_order_not_allowed", order_type="MARKET", price=None)
        self.assertIn("시장가", e.message)
        self.env.settings["allow_market_orders"] = True
        p = self.prepare(order_type="MARKET", price=None)
        self.assertEqual(p.payload["body"], {"symbol": "005930", "side": "BUY", "orderType": "MARKET", "quantity": "10"})
        self.assertEqual(p.payload["est_krw"], "700000")  # 현재가 기준 추정
        self.assertIn("시장가", p.title)
        self.assertIn("승인한 시점의 호가로 체결", "\n".join(p.lines))

    def test_us_amount_order(self):
        self.env.settings["allow_market_orders"] = True
        self.env.settings["max_order_krw"] = "5000000"
        p = self.prepare(symbol="AAPL", order_type="MARKET", price=None, quantity=None, order_amount="500")
        self.assertEqual(p.payload["body"], {"symbol": "AAPL", "side": "BUY", "orderType": "MARKET", "orderAmount": "500"})
        self.assertEqual(p.payload["est_krw"], "700000")
        self.assertIn("$500.00어치", "\n".join(p.lines))
        # 국내 종목·지정가에는 금액 주문을 쓸 수 없다
        with self.assertRaises(AddonError):
            self.prepare(order_type="MARKET", price=None, quantity=None, order_amount="500")
        with self.assertRaises(AddonError):
            self.prepare(symbol="AAPL", price="190", quantity=None, order_amount="500")

    def test_fractional_us_market_sell_only(self):
        self.env.settings["allow_market_orders"] = True
        p = self.prepare(symbol="AAPL", side="SELL", order_type="MARKET", price=None, quantity="1.5", from_owner=True)
        self.assertEqual(p.payload["body"]["quantity"], "1.5")
        with self.assertRaises(AddonError):
            self.prepare(symbol="AAPL", side="SELL", order_type="MARKET", price=None, quantity="1.1234567")
        with self.assertRaises(AddonError):
            self.prepare(symbol="AAPL", side="BUY", order_type="MARKET", price=None, quantity="1.5")
        with self.assertRaises(AddonError):
            self.prepare(quantity="1.5")

    def test_high_value(self):
        self.fake.buying_power["KRW"] = "100000000000"
        self.env.settings.update(max_order_krw="5000000000", daily_max_krw="9000000000")
        e = self.refused("high_value_refused", quantity="1429")  # 100,030,000원: 1억 원 이상
        self.assertIn("고액", e.message)
        self.refused("high_value_refused", quantity="5000")
        # 1억 미만은 설정과 상관없이 플래그가 없다
        p = self.prepare(quantity="715")  # 50,050,000원
        self.assertNotIn("confirmHighValueOrder", p.payload["body"])
        # 허용을 켜면 1억 근처(9천만 원 이상)부터 플래그를 넣는다
        self.env.settings["allow_high_value"] = True
        small = self.prepare(quantity="715")
        self.assertNotIn("confirmHighValueOrder", small.payload["body"])
        big = self.prepare(quantity="1429")
        self.assertIs(big.payload["body"]["confirmHighValueOrder"], True)
        self.assertIn("confirmHighValueOrder", "\n".join(big.lines))
        near = self.prepare(quantity="1357")  # 94,990,000원: 추정 오차를 감안해 플래그
        self.assertIs(near.payload["body"]["confirmHighValueOrder"], True)
        # 30억 원 이상은 허용해도 받지 않는다
        self.env.settings["max_order_krw"] = "100000000000"
        self.env.settings["daily_max_krw"] = "100000000000"
        self.refused("max_order_amount", quantity="42858")  # 3,000,060,000원

    def test_price_out_of_range(self):
        e = self.refused("price_out_of_range", price="100000")  # 상한 91,000
        self.assertIn("91,000원", e.message)
        self.refused("price_out_of_range", price="40000")  # 하한 49,000

    def test_buying_power_and_sellable(self):
        self.fake.buying_power["KRW"] = "600000"
        self.refused("insufficient_buying_power")
        self.fake.sellable["005930"] = "5"
        self.refused("insufficient_sellable_quantity", side="SELL", from_owner=True)  # 10주 > 5주
        self.fake.sellable["005930"] = "10"
        p = self.prepare(side="SELL", from_owner=True)
        self.assertIn("판매 가능 수량: 10주", "\n".join(p.lines))
        self.assertEqual(p.payload["body"]["side"], "SELL")

    def test_opposite_pending_order_is_refused_for_kr_only(self):
        with self.fake.lock:
            self.fake._new_order({"symbol": "005930", "side": "SELL", "orderType": "LIMIT", "quantity": "1", "price": "80000"}, None)
        self.refused("opposite_pending_order_exists")
        self.prepare(side="SELL", quantity="1", price="80000", from_owner=True)  # 같은 방향은 된다

    def test_validation(self):
        bad = [
            dict(price=None),  # 지정가인데 price 없음
            dict(order_type="MARKET"),  # 시장가에 price
            dict(quantity=None),  # 수량도 금액도 없음
            dict(order_amount="100"),  # 수량과 금액 둘 다
            dict(price=70000.5),  # float
            dict(quantity=10.0),
            dict(price="7e4"),
            dict(price="-1"),
            dict(quantity="0"),
            dict(quantity="abc"),
            dict(quantity="1,5"),  # 쉼표는 소수점이 아니다: 15주로 읽지 않는다
            dict(price="70,000"),
            dict(quantity="1" * 31),
            dict(side="HOLD"),
            dict(side=None),
            dict(order_type="STOP"),
            dict(symbol="삼성전자"),
            dict(symbol=None),
            dict(time_in_force="CLS"),  # CLS는 미국 지정가만
            dict(time_in_force="GTC"),
        ]
        for params in bad:
            with self.assertRaises(AddonError, msg=str(params)) as cm:
                self.prepare(**params)
            self.assertIn(cm.exception.code, ("bad_params",), (params, cm.exception.message))
        self.assertEqual(self.posts(), [])

    def test_int_params_are_accepted(self):
        p = self.prepare(quantity=10, price=70000)
        self.assertEqual(p.payload["body"]["quantity"], "10")

    def test_time_in_force_rules(self):
        p = self.prepare(time_in_force="OPG")
        self.assertEqual(p.payload["body"]["timeInForce"], "OPG")
        self.assertNotIn("timeInForce", self.prepare(time_in_force="DAY").payload["body"])
        with self.assertRaises(AddonError):
            self.prepare(symbol="AAPL", price="190.5", quantity="1", time_in_force="OPG")
        p = self.prepare(symbol="AAPL", price="190.5", quantity="1", time_in_force="CLS")
        self.assertEqual(p.payload["body"]["timeInForce"], "CLS")

    def test_stock_checks(self):
        self.refused("stock_not_found", symbol="ZZZZ")
        self.refused("trading_suspended", symbol="999999", price="1000")
        self.refused("stock_not_found", symbol="0101N1")  # 영숫자 코드도 그대로 조회한다
        p = self.prepare(symbol="0101n0", price="10000")  # 영숫자 국내 코드, 소문자는 올린다
        self.assertEqual(p.payload["body"]["symbol"], "0101N0")

    def test_alphanumeric_market_decides_country_not_symbol_shape(self):
        self.env.settings["markets"] = "US"
        self.refused("market_not_allowed", symbol="0101N0", price="10000")

    def test_worst_case_payload_fits_the_card(self):
        self.fake.buying_power["USD"] = "1000000"
        self.env.settings.update(max_order_krw="500000000", daily_max_krw="500000000", allow_high_value=True,
                                 allow_market_orders=True)
        p = self.prepare(symbol="AAPL", price="190.50", quantity="1000", time_in_force="CLS")
        self.assertLessEqual(len(json.dumps(p.payload, indent=2, ensure_ascii=False)), 1200)

    def test_lines_are_capped_at_12(self):
        p = self.prepare(symbol="035720", price="50000")
        self.assertLessEqual(len(p.lines), 12)
        self.assertTrue(all(len(x) <= 200 for x in p.lines), [len(x) for x in p.lines])

    def test_optional_reads_degrade_but_auth_errors_propagate(self):
        orig = self.fake._dispatch

        def dispatch(method, path, query, body):
            if path.endswith("/warnings") or path == "/api/v1/commissions":
                from fake_toss import _Bad
                raise _Bad(500, "internal-error")
            return orig(method, path, query, body)

        self.fake._dispatch = dispatch
        p = self.prepare()
        text = "\n".join(p.lines)
        self.assertIn("유의 종목 여부: 확인하지 못했다", text)
        self.assertNotIn("수수료 추정", text)
        self.fake._dispatch = orig
        self.fake.ip_blocked = True
        with self.assertRaises(AddonError) as cm:
            self.prepare()
        self.assertEqual(cm.exception.code, "ip_not_allowed")


class CommitTest(PlaceBase):
    def test_commit_sends_payload_with_client_order_id_from_action(self):
        p = self.prepare()
        r = self.commit(p)
        sent = self.posts()[0]
        self.assertEqual(sent["body"], dict(p.payload["body"], clientOrderId=ACTION))
        self.assertEqual(sent["account"], "1")
        self.assertIn("application/json", sent["content_type"])
        self.assertIn("주문을 접수했다", r.text)
        oid = r.data["orderId"]
        self.assertIn(oid, r.text)
        self.assertEqual(r.data["clientOrderId"], ACTION)
        self.assertEqual(list(self.fake.orders), [oid])
        self.assertEqual(self.svc.ledger.total_today(), Decimal(700000))
        self.assertEqual(self.svc.ledger.find(ACTION)["result_id"], oid)

    def test_client_order_id_is_36_chars_max_and_clean(self):
        p = self.prepare()
        self.commit(p, action="a" * 50)
        self.assertEqual(self.posts()[0]["body"]["clientOrderId"], "a" * 36)
        p = self.prepare()
        self.commit(p, action="id with*bad chars!1234")
        self.assertEqual(self.posts()[1]["body"]["clientOrderId"], "idwithbadchars1234")

    def test_no_action_id_means_no_request(self):
        p = self.prepare()
        for action in (None, ""):
            with self.assertRaises(AddonError) as cm:
                self.commit(p, action=action)
            self.assertEqual(cm.exception.code, "no_action_id")
        self.assertEqual(self.posts(), [])

    def test_commit_does_not_use_prepare_state_or_extra_keys(self):
        # 데몬이 돌려준 payload만으로 실행된다: 새 서비스(프로세스 재시작)에서도 같은 결과
        p = self.prepare()
        again = make_service(self.fake, self.tmp.name)
        r = again.svc.actions.commit("toss.order_place", json.loads(json.dumps(p.payload)), Ctx(ACTION))
        self.assertIn("주문을 접수했다", r.text)

    def test_lost_response_is_resent_with_same_client_order_id(self):
        self.fake.drop_orders = 1  # 접수는 됐지만 응답이 사라진다
        p = self.prepare()
        r = self.commit(p)
        self.assertEqual(len(self.posts()), 2)
        self.assertEqual({c["body"]["clientOrderId"] for c in self.posts()}, {ACTION})
        self.assertEqual(len(self.fake.orders), 1)  # 주문은 하나
        self.assertEqual(r.data["orderId"], list(self.fake.orders)[0])
        self.assertEqual(self.svc.ledger.total_today(), Decimal(700000))  # 장부도 한 번

    def test_timeout_is_resent_once(self):
        self.env = make_service(self.fake, self.tmp.name, timeout=0.3)
        self.act = self.env.svc.actions
        self.fake.stall_orders = 1
        self.fake.stall_seconds = 1.0
        r = self.commit(self.prepare())
        self.assertEqual(len(self.posts()), 2)
        self.assertEqual(len(self.fake.orders), 1)
        self.assertIn("주문을 접수했다", r.text)

    def test_server_error_is_resent_once(self):
        self.fake.fail_server_orders = 1
        self.commit(self.prepare())
        self.assertEqual(len(self.posts()), 2)
        self.assertEqual(len(self.fake.orders), 1)

    def test_persistent_failure_is_unknown_result_and_not_recorded(self):
        self.fake.drop_orders = 5
        p = self.prepare()
        with self.assertRaises(AddonError) as cm:
            self.commit(p)
        self.assertEqual(cm.exception.code, "unknown_result")
        self.assertIn("toss.orders", cm.exception.message)
        self.assertIn(ACTION, cm.exception.message)
        self.assertEqual(len(self.posts()), 2)  # 한 번만 다시 보낸다
        self.assertEqual(self.svc.ledger.total_today(), Decimal(0))
        self.assertIsNone(self.svc.ledger.find(ACTION))

    def test_request_in_progress_is_polled(self):
        self.fake.in_progress_orders = 2
        r = self.commit(self.prepare())
        self.assertEqual(len(self.posts()), 3)
        self.assertEqual(len(self.fake.orders), 1)
        self.assertEqual(self.env.clock.sleeps.count(1.0), 2)
        self.assertIn("주문을 접수했다", r.text)

    def test_request_in_progress_gives_up_as_unknown_result(self):
        self.fake.in_progress_orders = 10
        with self.assertRaises(AddonError) as cm:
            self.commit(self.prepare())
        self.assertEqual(cm.exception.code, "unknown_result")  # 처음 요청은 아직 처리 중이다: 곧 접수될 수 있다
        self.assertIn("toss.orders", cm.exception.message)
        self.assertIn(ACTION, cm.exception.message)
        self.assertEqual(len(self.posts()), 4)  # 처음 + 확인 3번
        self.assertEqual(self.svc.ledger.total_today(), Decimal(0))

    def test_idempotency_conflict_is_reported(self):
        self.commit(self.prepare())
        other = make_service(self.fake, self.tmp.name + "-other")  # 장부가 다른 서비스: 같은 승인 id로 내용이 다른 요청
        import os
        os.makedirs(self.tmp.name + "-other", exist_ok=True)
        self.addCleanup(lambda: __import__("shutil").rmtree(self.tmp.name + "-other", ignore_errors=True))
        p2 = other.svc.actions.prepare_place({"symbol": "005930", "side": "BUY", "order_type": "LIMIT", "quantity": "9", "price": "70000"}, Ctx())
        with self.assertRaises(AddonError) as cm:
            other.svc.actions.commit("toss.order_place", p2.payload, Ctx(ACTION))
        self.assertEqual(cm.exception.code, "idempotency_key_conflict")
        self.assertEqual(len(self.fake.orders), 1)

    def test_same_action_twice_sends_once(self):
        p = self.prepare()
        first = self.commit(p)
        second = self.commit(p)
        self.assertEqual(len(self.posts()), 1)
        self.assertTrue(second.data["duplicate"])
        self.assertIn(first.data["orderId"], second.text)
        self.assertEqual(self.svc.ledger.total_today(), Decimal(700000))

    def test_ledger_is_only_written_after_success(self):
        self.fake.hours_closed = True
        p = self.prepare()
        with self.assertRaises(AddonError) as cm:
            self.commit(p)
        self.assertEqual(cm.exception.code, "order_hours_closed")
        self.assertIn("주문을 받을 수 없는 시간", cm.exception.message)
        self.assertEqual(self.svc.ledger.total_today(), Decimal(0))
        self.assertEqual(len(self.posts()), 1)  # 서버의 거절은 다시 보내지 않는다
        self.fake.hours_closed = False
        self.commit(p, action="b" * 32)
        self.assertEqual(self.svc.ledger.total_today(), Decimal(700000))

    def test_high_value_without_flag_is_rejected_by_toss(self):
        payload = {"method": "POST", "path": "/api/v1/orders", "account": "1", "est_krw": "0", "book": "lucia", "book_krw": "0",
                   "body": {"symbol": "005930", "side": "BUY", "orderType": "LIMIT", "quantity": "1000", "price": "100000"}}
        with self.assertRaises(AddonError) as cm:
            self.act.commit("toss.order_place", payload, Ctx(ACTION))
        self.assertEqual(cm.exception.code, "confirm_high_value_required")
        self.assertNotIn("confirmHighValueOrder", self.posts()[0]["body"])  # 애드온이 몰래 켜지 않는다

    def test_commit_rechecks_daily_cap_for_cards_approved_back_to_back(self):
        self.env.settings["daily_max_krw"] = "1000000"
        a = self.prepare(quantity="8")  # 560,000원
        b = self.prepare(quantity="8")  # 카드 둘이 같은 시점에 올라간다
        self.commit(a, action="a" * 32)
        with self.assertRaises(AddonError) as cm:
            self.commit(b, action="b" * 32)
        self.assertEqual(cm.exception.code, "daily_limit_exceeded")
        self.assertEqual(len(self.posts()), 1)

    def test_simultaneous_commits_cannot_exceed_the_daily_cap(self):
        import threading

        self.env.settings["daily_max_krw"] = "1000000"
        cards = [self.prepare(quantity="8") for _ in range(4)]  # 560,000원짜리 넷: 하나만 들어간다
        results = []

        def go(i):
            try:
                self.commit(cards[i], action=("%d" % i) * 32)
                results.append("ok")
            except AddonError as e:
                results.append(e.code)

        threads = [threading.Thread(target=go, args=(i,)) for i in range(4)]
        [th.start() for th in threads]
        [th.join() for th in threads]
        self.assertEqual(sorted(results), ["daily_limit_exceeded"] * 3 + ["ok"])
        self.assertEqual(len(self.posts()), 1)
        self.assertEqual(self.svc.ledger.total_today(), Decimal(560000))

    def test_flag_is_refused_at_commit_when_high_value_was_switched_off(self):
        self.fake.buying_power["KRW"] = "100000000000"
        self.env.settings.update(max_order_krw="5000000000", daily_max_krw="9000000000", allow_high_value=True)
        p = self.prepare(quantity="1429")  # 1억 원 이상: 플래그가 든 카드
        self.assertIs(p.payload["body"]["confirmHighValueOrder"], True)
        self.env.settings["allow_high_value"] = False  # 카드를 올린 뒤 끈다
        with self.assertRaises(AddonError) as cm:
            self.commit(p)
        self.assertEqual(cm.exception.code, "high_value_refused")
        self.assertEqual(self.posts(), [])

    def test_commit_rechecks_per_order_cap_when_setting_was_lowered(self):
        p = self.prepare()
        self.env.settings["max_order_krw"] = "500000"
        with self.assertRaises(AddonError) as cm:
            self.commit(p)
        self.assertEqual(cm.exception.code, "limit_exceeded")
        self.assertEqual(self.posts(), [])

    def test_payload_is_validated_before_sending(self):
        good = self.prepare().payload
        cases = {
            "path": dict(good, path="/api/v1/orders/abc/cancel"),
            "method": dict(good, method="DELETE"),
            "account": dict(good, account="1; DROP"),
            "extra body key": dict(good, body=dict(good["body"], evil="x")),
            "est": dict(good, est_krw="-5"),
            "not dict": "payload",
            "body not dict": dict(good, body=None),
        }
        for name, payload in cases.items():
            with self.assertRaises(AddonError, msg=name) as cm:
                self.act.commit("toss.order_place", payload, Ctx(ACTION))
            self.assertEqual(cm.exception.code, "bad_payload", name)
        self.assertEqual(self.posts(), [])
        with self.assertRaises(AddonError):
            self.act.commit("toss.holdings", good, Ctx(ACTION))

    def test_ledger_write_failure_does_not_turn_success_into_error(self):
        p = self.prepare()

        def boom(*a, **k):
            raise OSError("disk full")

        self.svc.ledger.record = boom
        r = self.commit(p)
        self.assertIn("주문을 접수했다", r.text)
        self.assertIn("하루 장부에 적지 못했다", r.text)

    def test_unreadable_ledger_blocks_money(self):
        with open(self.svc.ledger.path, "w", encoding="utf-8") as f:
            f.write("garbage")
        with self.assertRaises(AddonError) as cm:
            self.prepare()
        self.assertEqual(cm.exception.code, "ledger_unreadable")
        self.assertEqual(self.posts(), [])

    def test_token_revoked_during_commit_is_handled(self):
        p = self.prepare()
        self.fake.issue_token_elsewhere()
        r = self.commit(p)
        self.assertIn("주문을 접수했다", r.text)
        self.assertEqual(len(self.fake.orders), 1)


if __name__ == "__main__":
    unittest.main()
