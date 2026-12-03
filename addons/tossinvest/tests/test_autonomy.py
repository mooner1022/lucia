"""자율 실행(카드 없이): 루시아 몫 밖의 동작은 confirm=True, 예약에 수수료·여유, 결과 모름 예약이 남으면 새 매수 차단, 고액 거절."""

import math
import unittest
from decimal import Decimal

from lucia_addon import AddonError

from helpers import Ctx
from test_book import BookBase
from toss import book as B
from toss import reserve

D = Decimal


def posts(fake, path="/api/v1/orders"):
    return [c for c in fake.calls if c["method"] == "POST" and c["path"] == path]


class ConfirmFlagsTest(BookBase):
    def setUp(self):
        super().setUp()
        self.env.settings.update(max_order_krw="1000000000", daily_max_krw="10000000000", lucia_principal_krw="100000000000")

    def sell_params(self, **kw):
        base = {"symbol": "005930", "quantity": "10", "expire_date": "2026-12-31",
                "first": {"side": "SELL", "trigger_price": "75000", "order_price": "74900"}}
        base.update(kw)
        return base

    def buy_params(self, **kw):
        base = {"symbol": "005930", "type": "SINGLE", "quantity": "10", "order_type": "LIMIT", "expire_date": "2026-12-31",
                "first": {"side": "BUY", "trigger_price": "68000", "order_price": "68100"}}
        base.update(kw)
        return base

    def test_actions_inside_the_book_need_no_card(self):
        self.assertIs(self.prep("BUY", "10", "50000").confirm, False)
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")  # 루시아 몫 10주
        self.fake.auto_fill = False
        self.assertIs(self.prep("SELL", "10", "60000").confirm, False)  # 루시아 몫 매도
        _, r = self.place("BUY", "4", "50000")
        oid = r.data["orderId"]
        self.assertIs(self.act.prepare_modify({"order_id": oid, "price": "52000"}, Ctx()).confirm, False)  # 루시아가 낸 주문 정정
        self.assertIs(self.act.prepare_cancel({"order_id": oid}, Ctx()).confirm, False)
        p = self.act.prepare_conditional_place(self.buy_params(), Ctx())
        self.assertIs(p.confirm, False)  # 조건 매수
        r = self.act.commit("toss.conditional_order_place", p.payload, Ctx(self.aid()))
        c = self.act.prepare_conditional_cancel({"conditional_order_id": r.data["conditionalOrderId"]}, Ctx())
        self.assertIs(c.confirm, False)  # 루시아가 건 조건 주문 취소
        self.assertIs(self.act.prepare_conditional_place(self.sell_params(), Ctx()).confirm, False)  # 루시아 몫 조건 매도
        oto = self.buy_params(type="OTO", second={"side": "SELL", "trigger_price": "75000", "order_price": "74900"})
        self.assertIs(self.act.prepare_conditional_place(oto, Ctx()).confirm, False)

    def test_actions_outside_the_book_need_a_card(self):
        self.fake.held["005930"] = D(20)  # 사용자가 원래 가진 주식
        p = self.prep("SELL", "10", "60000", from_owner=True)
        self.assertEqual(p.payload["book"], "owner")
        self.assertIs(p.confirm, True)  # 내 주식 매도
        with self.fake.lock:  # 루시아가 내지 않은 주문(앱에서 낸 매수·매도)
            buy = self.fake._new_order({"symbol": "005930", "side": "BUY", "orderType": "LIMIT", "quantity": "10", "price": "50000"}, None)
            sell = self.fake._new_order({"symbol": "005930", "side": "SELL", "orderType": "LIMIT", "quantity": "5", "price": "80000"}, None)
        self.assertIs(self.act.prepare_modify({"order_id": buy, "price": "49000"}, Ctx()).confirm, True)
        self.assertIs(self.act.prepare_modify({"order_id": sell, "price": "81000"}, Ctx()).confirm, True)
        self.assertIs(self.act.prepare_cancel({"order_id": buy}, Ctx()).confirm, True)
        cond = self.act.prepare_conditional_place(self.sell_params(from_owner=True), Ctx())
        self.assertEqual(cond.payload["book"], "owner")
        self.assertIs(cond.confirm, True)  # 내 주식의 조건 매도
        r = self.act.commit("toss.conditional_order_place", cond.payload, Ctx(self.aid()))
        c = self.act.prepare_conditional_cancel({"conditional_order_id": r.data["conditionalOrderId"]}, Ctx())
        self.assertIs(c.confirm, True)  # 루시아 몫이 아닌 조건 주문 취소

    def test_high_value_flag_needs_a_card_everywhere(self):
        self.fake.buying_power["KRW"] = "100000000000"
        self.env.settings["allow_high_value"] = True
        small = self.prep("BUY", "700", "70000")  # 4,900만 원: 플래그 없음
        self.assertNotIn("confirmHighValueOrder", small.payload["body"])
        self.assertIs(small.confirm, False)
        big = self.prep("BUY", "1357", "70000")  # 9,499만 원: 플래그를 켠다
        self.assertIs(big.payload["body"]["confirmHighValueOrder"], True)
        self.assertIs(big.confirm, True)
        r = self.act.commit("toss.order_place", big.payload, Ctx(self.aid()))
        m = self.act.prepare_modify({"order_id": r.data["orderId"], "price": "70100"}, Ctx())
        self.assertIs(m.payload["body"]["confirmHighValueOrder"], True)
        self.assertIs(m.confirm, True)
        c = self.act.prepare_conditional_place(self.buy_params(quantity="1357", first={
            "side": "BUY", "trigger_price": "70000", "order_price": "70000"}), Ctx())
        self.assertIs(c.payload["body"]["confirmHighValueOrder"], True)
        self.assertIs(c.confirm, True)


class ReserveMarginTest(BookBase):
    def test_limit_buy_reserves_the_commission(self):
        p = self.prep("BUY", "10", "50000")
        self.assertEqual((p.payload["est_krw"], p.payload["book_krw"]), ("500000", "500075"))  # 한도는 예상 금액, 예약은 수수료 포함

    def test_margins_are_named_constants(self):
        self.assertEqual((reserve.MARKET_MARGIN, reserve.FX_MARGIN, reserve.FEE_FALLBACK_RATE), (D("0.03"), D("0.02"), D("0.002")))

    def test_market_orders_add_the_market_margin(self):
        self.env.settings["allow_market_orders"] = True
        p = self.prep("BUY", "10", None, order_type="MARKET")
        self.assertEqual(p.payload["est_krw"], "700000")
        self.assertEqual(p.payload["book_krw"], "721109")  # 700,000 × 1.03 × 1.00015 = 721,108.15 → 올림
        line = [x for x in p.lines if "루시아 가용" in x][0]
        self.assertIn("수수료 0.015%·시장가 +3%", line)
        self.assertIn("예약 721,109원", line)

    def test_usd_orders_add_the_fx_margin_and_market_both(self):
        self.env.settings.update(lucia_principal_krw="5000000", allow_market_orders=True)
        limit = self.prep("BUY", "2", "190", symbol="AAPL")
        self.assertEqual(limit.payload["book_krw"], "543183")  # 532,000 × 1.02 × 1.001
        self.assertIn("수수료 0.1%·환율 +2%", [x for x in limit.lines if "루시아 가용" in x][0])
        market = self.prep("BUY", "2", None, symbol="AAPL", order_type="MARKET")
        expect = math.ceil(D("533400") * D("1.02") * D("1.03") * D("1.001"))  # 2주 × $190.5 × 1,400원
        self.assertEqual(market.payload["book_krw"], str(expect))
        self.assertIn("수수료 0.1%·환율 +2%·시장가 +3%", [x for x in market.lines if "루시아 가용" in x][0])
        amount = self.act.prepare_place({"symbol": "AAPL", "side": "BUY", "order_type": "MARKET", "order_amount": "500"}, Ctx())
        self.assertEqual(amount.payload["book_krw"], str(math.ceil(D("700000") * D("1.02") * D("1.001"))))  # 금액 주문은 가격 여유 없음

    def test_fee_fallback_when_commissions_cannot_be_read(self):
        orig = self.fake._dispatch

        def dispatch(method, path, query, body):
            if path == "/api/v1/commissions":
                from fake_toss import _Bad
                raise _Bad(500, "internal-error")
            return orig(method, path, query, body)

        self.fake._dispatch = dispatch
        p = self.prep("BUY", "10", "50000")
        self.assertEqual(p.payload["book_krw"], "501000")  # 0.2%
        self.assertIn("수수료 0.2%", [x for x in p.lines if "루시아 가용" in x][0])

    def test_the_reservation_decides_the_cap(self):
        self.env.settings["lucia_principal_krw"] = "700100"
        e = self.refused("lucia_budget_exceeded", self.prep, "BUY", "10", "70000")  # 예상 700,000원은 들어가지만 예약 700,105원은 안 된다
        self.assertIn("이번 예상 금액 700,105원", e.message)
        self.env.settings["lucia_principal_krw"] = "700105"
        self.prep("BUY", "10", "70000")

    def test_reservation_matches_the_real_cost_after_the_fill(self):
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")
        self.assertEqual(self.sm()["available"], D("499925.00"))  # 예약 500,075 = 실제 원가 500,075: 체결 전후 가용이 같다


class UnresolvedGateTest(BookBase):
    def make_unknown(self):
        self.fake.in_progress_orders = 10  # 토스는 접수하지 않았다: 결과 모름 예약만 남는다
        p = self.prep("BUY", "10", "50000")
        self.refused("unknown_result", self.act.commit, "toss.order_place", p.payload, Ctx(self.aid()))
        self.fake.in_progress_orders = 0
        self.assertEqual(len(B.unresolved(self.state())), 1)

    def test_autonomous_buys_are_refused_while_a_result_is_unknown(self):
        self.make_unknown()
        sent = len(posts(self.fake))
        e = self.refused("lucia_unresolved_orders", self.act.prepare_place, {
            "symbol": "005930", "side": "BUY", "quantity": "1", "price": "50000"}, Ctx(autonomous=True))
        self.assertIn("결과를 모르는 주문 1건", e.message)
        self.assertIn("카드 없이는 새로 사지 않는다", e.message)
        self.assertEqual(len(posts(self.fake)), sent)  # 새 요청은 나가지 않았다
        sell_cond = {"symbol": "005930", "type": "SINGLE", "quantity": "1", "order_type": "LIMIT", "expire_date": "2026-12-31",
                     "first": {"side": "BUY", "trigger_price": "68000", "order_price": "68100"}}
        self.refused("lucia_unresolved_orders", self.act.prepare_conditional_place, sell_cond, Ctx(autonomous=True))

    def test_cards_are_required_instead_when_a_human_is_there(self):
        self.make_unknown()
        p = self.prep("BUY", "1", "50000")
        self.assertIs(p.confirm, True)
        self.assertIn("결과를 모르는 주문 1건", "\n".join(p.lines))
        self.assertIn("카드로만", "\n".join(p.lines))

    def test_a_card_prepared_earlier_cannot_run_autonomously_after_the_unknown_appears(self):
        card = self.prep("BUY", "2", "50000")
        self.make_unknown()
        sent = len(posts(self.fake))
        e = self.refused("lucia_unresolved_orders", self.act.commit, "toss.order_place", card.payload, Ctx(self.aid(), autonomous=True))
        self.assertIn("결과를 모르는", e.message)
        self.assertEqual(len(posts(self.fake)), sent)
        self.act.commit("toss.order_place", card.payload, Ctx(self.aid()))  # 사용자가 카드로 승인하면 된다(원금 안)
        self.assertEqual(len(posts(self.fake)), sent + 1)

    def test_sells_and_cancels_are_not_blocked(self):
        self.fake.auto_fill = True
        self.place("BUY", "5", "50000")
        self.fake.auto_fill = False
        self.make_unknown()
        p = self.act.prepare_place({"symbol": "005930", "side": "SELL", "quantity": "5", "price": "60000"}, Ctx(autonomous=True))
        self.assertIs(p.confirm, False)

    def test_budget_lists_unresolved_items_and_buys_resume_once_it_is_ruled_out(self):
        self.make_unknown()
        out = self.svc.budget({})
        self.assertIn("확인되지 않은 주문 1건", out.text)
        self.assertIn("카드 없는 매수는 이것이 풀릴 때까지 막힌다", out.text)
        self.assertEqual(out.data["unresolved"][0]["symbol"], "005930")
        self.later(minutes=16)  # 완전한 목록에 닮은 주문이 없다
        p = self.act.prepare_place({"symbol": "005930", "side": "BUY", "quantity": "1", "price": "50000"}, Ctx(autonomous=True))
        self.assertIs(p.confirm, False)
        self.assertEqual(B.unresolved(self.state()), [])


class AutonomousHighValueTest(BookBase):
    def setUp(self):
        super().setUp()
        self.fake.buying_power["KRW"] = "100000000000"
        self.env.settings.update(max_order_krw="5000000000", daily_max_krw="9000000000", lucia_principal_krw="100000000000",
                                 allow_high_value=True)
        self.auto = Ctx(autonomous=True)

    def prep_auto(self, qty, price="70000", **kw):
        params = {"symbol": "005930", "side": "BUY", "quantity": qty, "price": price}
        params.update(kw)
        return self.act.prepare_place(params, self.auto)

    def test_high_value_goes_to_a_card_even_when_autonomous(self):
        for qty in ("1357", "1429", "5000"):  # 9,499만 원(플래그 구간)·1억 3만 원·3억 5천만 원
            p = self.prep_auto(qty)
            self.assertIs(p.payload["body"]["confirmHighValueOrder"], True, qty)
            self.assertIs(p.confirm, True, qty)  # 데몬이 카드로 돌린다(카드를 올릴 수 없는 실행이면 하지 않는다)

    def test_without_high_value_allowed_autonomy_stays_below_one_hundred_million(self):
        self.env.settings["allow_high_value"] = False
        p = self.prep_auto("1357")  # 9,499만 원: 플래그 없이(토스가 고액으로 보면 거절한다)
        self.assertNotIn("confirmHighValueOrder", p.payload["body"])
        self.assertIs(p.confirm, False)
        self.refused("high_value_refused", self.prep_auto, "1429")

    def test_commit_refuses_a_flagged_request_when_run_autonomously(self):
        card = self.prep("BUY", "1357", "70000")
        self.assertIs(card.payload["body"]["confirmHighValueOrder"], True)
        self.refused("high_value_refused", self.act.commit, "toss.order_place", card.payload, Ctx(self.aid(), autonomous=True))
        self.assertEqual(posts(self.fake), [])
        self.act.commit("toss.order_place", card.payload, Ctx(self.aid()))  # 카드로는 실행된다
        self.assertEqual(len(posts(self.fake)), 1)

    def test_modify_and_conditional_follow_the_same_rule(self):
        _, r = self.place("BUY", "1357", "70000")
        m = self.act.prepare_modify({"order_id": r.data["orderId"], "price": "73700"}, self.auto)  # 1억 원 이상
        self.assertIs(m.payload["body"]["confirmHighValueOrder"], True)
        self.assertIs(m.confirm, True)
        cond = {"symbol": "005930", "type": "SINGLE", "quantity": "1429", "order_type": "LIMIT", "expire_date": "2026-12-31",
                "first": {"side": "BUY", "trigger_price": "70000", "order_price": "70000"}}
        c = self.act.prepare_conditional_place(cond, self.auto)
        self.assertIs(c.payload["body"]["confirmHighValueOrder"], True)
        self.assertIs(c.confirm, True)

    def test_commit_refuses_big_requests_without_a_card_even_if_the_payload_looks_small(self):
        card = self.prep("BUY", "1429", "70000")
        forged = dict(card.payload, body={k: v for k, v in card.payload["body"].items() if k != "confirmHighValueOrder"})
        self.refused("high_value_refused", self.act.commit, "toss.order_place", forged, Ctx(self.aid(), autonomous=True))  # est_krw ≥ 1억


class AutonomousFlowTest(BookBase):
    def test_in_book_round_trip_runs_without_a_card(self):
        self.fake.auto_fill = True
        auto = lambda: Ctx(self.aid(), autonomous=True)  # noqa: E731
        p = self.act.prepare_place({"symbol": "005930", "side": "BUY", "quantity": "10", "price": "50000"}, Ctx(autonomous=True))
        self.assertIs(p.confirm, False)
        self.act.commit("toss.order_place", p.payload, auto())
        s = self.act.prepare_place({"symbol": "005930", "side": "SELL", "quantity": "10", "price": "60000"}, Ctx(autonomous=True))
        self.assertIs(s.confirm, False)
        self.act.commit("toss.order_place", s.payload, auto())
        self.assertEqual(self.sm()["available"], D("1098935.00"))

    def test_autonomous_commit_refuses_out_of_book_payloads(self):
        self.fake.held["005930"] = D(10)
        card = self.prep("SELL", "10", "60000", from_owner=True)
        self.assertIs(card.confirm, True)
        e = self.refused("autonomous_out_of_book", self.act.commit, "toss.order_place", card.payload, Ctx(self.aid(), autonomous=True))
        self.assertIn("카드로 청한다", e.message)
        self.assertEqual(posts(self.fake), [])
        self.act.commit("toss.order_place", card.payload, Ctx(self.aid()))  # 카드로는 된다
        self.assertEqual(len(posts(self.fake)), 1)


if __name__ == "__main__":
    unittest.main()
