"""루시아 몫(원금 상한 장부) 시험: 체결 기준 가용 금액, 예약, 부분 체결, 정정·취소, 내 주식 매도, 어긋남, 결과 모름, 조건 주문, 재시작."""

import json
import os
import tempfile
import unittest
from datetime import timedelta
from decimal import Decimal

from lucia_addon import AddonError

from fake_toss import FakeToss
from helpers import Ctx, make_service
from toss import book as B

D = Decimal


class BookBase(unittest.TestCase):
    PRINCIPAL = "1000000"

    def setUp(self):
        self.fake = FakeToss().start()
        self.addCleanup(self.fake.stop)
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.env = make_service(self.fake, self.tmp.name, lucia_principal_krw=self.PRINCIPAL,
                                max_order_krw="100000000", daily_max_krw="100000000")
        self.svc, self.act = self.env.svc, self.env.svc.actions
        self.fake.go_dynamic()  # 체결이 보유를 갱신한다
        self.fake.buying_power["KRW"] = "1000000000"
        self.fake.buying_power["USD"] = "100000"
        self.n = 0

    # ── 보조 ──
    def aid(self):
        self.n += 1
        return "%032x" % self.n

    def prep(self, side, qty, price, symbol="005930", **kw):
        params = {"symbol": symbol, "side": side, "quantity": qty, "price": price, "order_type": "LIMIT"}
        params.update(kw)
        return self.act.prepare_place(params, Ctx())

    def place(self, side, qty, price, symbol="005930", **kw):
        p = self.prep(side, qty, price, symbol, **kw)
        return p, self.act.commit("toss.order_place", p.payload, Ctx(self.aid()))

    def last_order(self):
        return list(self.fake.orders)[-1]

    def state(self):
        return self.svc.book.snapshot()

    def sm(self):
        return B.summary(self.state(), D(self.env.settings["lucia_principal_krw"]))

    def avail(self):
        return self.sm()["available"]

    def refused(self, code, fn, *a, **kw):
        with self.assertRaises(AddonError) as cm:
            fn(*a, **kw)
        self.assertEqual(cm.exception.code, code, cm.exception.message)
        return cm.exception

    def later(self, **delta):
        self.env.now_box["now"] += timedelta(**delta)


class ExampleTest(BookBase):
    def test_profit_makes_money_available_again(self):
        self.fake.auto_fill = True
        p, r = self.place("BUY", "10", "50000")
        self.assertIn("루시아 가용 금액 1,000,000원 → 주문 뒤 499,925원 (예약 500,075원: 수수료 0.015% 포함)", "\n".join(p.lines))
        self.assertEqual(p.payload["book"], "lucia")
        sm = self.sm()
        self.assertEqual(sm["open_cost"], D("500075.00"))  # 500,000 + 수수료 75
        self.assertEqual(sm["reserved"], D(0))
        self.assertEqual(sm["available"], D("499925.00"))  # ≈ 499,9xx
        self.assertEqual(B.lucia_qty(self.state(), "005930"), D(10))
        self.assertIn("루시아 가용 금액 499,925원", r.text)
        self.assertEqual(r.data["lucia"]["available_krw"], "499925.00")
        # 60,000원에 판다: 600,000 − 수수료 90 − 세금 900
        sp, sr = self.place("SELL", "10", "60000")
        self.assertEqual(sp.payload["book"], "lucia")
        self.assertIn("루시아 몫 매도", "\n".join(sp.lines))
        sm = self.sm()
        self.assertEqual(sm["realized"], D("98935.00"))  # ≈ +98,9xx
        self.assertEqual(self.state()["positions"], {})
        self.assertEqual(sm["available"], D("1098935.00"))  # 원금 + 실현 손익: 수익이 다시 쓸 수 있는 돈이 된다
        self.assertEqual(self.state()["pending"], {})
        text = self.svc.budget({}).text
        self.assertIn("가용 1,098,935원 = 원금 1,000,000원 + 실현 손익 +98,935원", text)
        # 늘어난 만큼 더 살 수 있다: 1,050,000원어치(원금보다 크다)
        self.fake.auto_fill = False
        self.env.settings["max_order_krw"] = "100000000"
        self.prep("BUY", "15", "70000")  # 1,050,000원 <= 1,098,935원

    def test_loss_reduces_available(self):
        self.fake.auto_fill = True
        self.place("BUY", "10", "60000")  # 원가 600,090
        self.place("SELL", "10", "50000")  # 500,000 − 75 − 750 = 499,175
        sm = self.sm()
        self.assertEqual(sm["realized"], D("-100915.00"))
        self.assertEqual(sm["available"], D("899085.00"))
        self.refused("lucia_budget_exceeded", self.prep, "BUY", "13", "70000")  # 910,000원 > 899,085원


class ReserveTest(BookBase):
    def test_pending_buy_reserves_and_overspend_is_refused_at_prepare(self):
        self.place("BUY", "10", "70000")  # 체결 전: 700,000원 예약
        sm = self.sm()
        self.assertEqual((sm["reserved"], sm["open_cost"], sm["available"]), (D("700105.00"), D(0), D("299895.00")))
        e = self.refused("lucia_budget_exceeded", self.prep, "BUY", "5", "70000")
        for part in ("원금 1,000,000원", "실현 손익 0원", "보유 원가 0원", "예약 700,105원", "가용 299,895원", "350,053원"):
            self.assertIn(part, e.message)
        p = self.prep("BUY", "4", "70000")  # 280,000원 + 수수료 42원을 예약한다
        self.assertIn("루시아 가용 금액 299,895원 → 주문 뒤 19,853원", "\n".join(p.lines))

    def test_cards_approved_in_a_row_cannot_overspend(self):
        a, b = self.prep("BUY", "8", "70000"), self.prep("BUY", "8", "70000")  # 각각 560,000원: 따로는 된다
        self.act.commit("toss.order_place", a.payload, Ctx(self.aid()))
        e = self.refused("lucia_budget_exceeded", self.act.commit, "toss.order_place", b.payload, Ctx(self.aid()))
        self.assertIn("예약 560,084원", e.message)
        self.assertEqual(len([c for c in self.fake.calls if c["method"] == "POST" and c["path"] == "/api/v1/orders"]), 1)

    def test_principal_zero_refuses_buys_but_not_sells_from_owner(self):
        self.env.settings["lucia_principal_krw"] = "0"
        self.refused("lucia_budget_zero", self.prep, "BUY", "1", "70000")
        self.assertIn("0원이라 매수하지 않는다", self.svc.budget({}).text)
        self.fake.held["005930"] = D(5)
        self.prep("SELL", "2", "70000", from_owner=True)

    def test_principal_change_applies_immediately(self):
        self.refused("lucia_budget_exceeded", self.prep, "BUY", "15", "70000")  # 1,050,000원
        self.env.settings["lucia_principal_krw"] = "2000000"
        self.prep("BUY", "15", "70000")
        self.env.settings["lucia_principal_krw"] = "500000"
        self.refused("lucia_budget_exceeded", self.prep, "BUY", "8", "70000")

    def test_buys_cannot_be_marked_from_owner(self):
        self.refused("bad_params", self.prep, "BUY", "1", "70000", from_owner=True)
        p = self.prep("BUY", "1", "70000")
        forged = dict(p.payload, book="owner")
        self.refused("bad_payload", self.act.commit, "toss.order_place", forged, Ctx(self.aid()))

    def test_unfilled_order_is_tagged_in_orders_and_budget(self):
        _, r = self.place("BUY", "10", "50000")
        oid = r.data["orderId"]
        self.assertIn("[루시아 몫]", self.svc.orders({}).text)
        text = self.svc.budget({}).text
        self.assertIn("진행 중인 주문 1건", text)
        self.assertIn("예약 500,075원", text)
        self.assertIn("루시아 몫: 원금 상한 1,000,000원 · 가용 499,925원", self.svc.holdings({}).text)
        self.assertEqual(self.svc.budget({}).data["pending"][0]["order_id"], oid)


class FillTest(BookBase):
    def test_partial_fills_account_only_the_new_part(self):
        _, r = self.place("BUY", "10", "50000")
        oid = r.data["orderId"]
        self.fake.fill(oid, qty=4)  # 4주: 200,000원 + 수수료 30
        self.svc.budget({})
        sm = self.sm()
        self.assertEqual(B.lucia_qty(self.state(), "005930"), D(4))
        self.assertEqual((sm["open_cost"], sm["reserved"], sm["available"]), (D("200030.00"), D("300045.00"), D("499925.00")))
        self.svc.budget({})  # 다시 정산해도 같은 체결을 두 번 세지 않는다
        self.assertEqual(self.sm()["open_cost"], D("200030.00"))
        self.fake.fill(oid, qty=6)  # 나머지 전량
        self.svc.budget({})
        sm = self.sm()
        self.assertEqual((sm["open_cost"], sm["reserved"], sm["available"]), (D("500075.00"), D(0), D("499925.00")))
        self.assertEqual(self.state()["pending"], {})  # 다 체결되면 항목이 닫힌다
        self.assertEqual(B.lucia_qty(self.state(), "005930"), D(10))

    def test_cancel_releases_the_reservation_and_keeps_the_filled_part(self):
        _, r = self.place("BUY", "10", "50000")
        oid = r.data["orderId"]
        self.fake.fill(oid, qty=4)
        c = self.act.prepare_cancel({"order_id": oid}, Ctx())
        self.assertEqual(c.payload["book"], "lucia")
        self.assertIn("루시아 몫 주문", "\n".join(c.lines))
        self.act.commit("toss.order_cancel", c.payload, Ctx(self.aid()))
        sm = self.sm()
        self.assertEqual((sm["reserved"], sm["open_cost"], sm["available"]), (D(0), D("200030.00"), D("799970.00")))
        self.assertEqual(self.state()["pending"], {})

    def test_cancel_or_replace_rejected_is_not_the_end_of_our_order(self):
        _, r = self.place("BUY", "10", "50000")
        self.fake.orders[r.data["orderId"]]["status"] = "CANCEL_REJECTED"  # 거부 기록이 우리 주문의 상태로 보이는 경우
        self.svc.budget({})
        self.assertEqual(len(self.state()["pending"]), 1)
        self.assertEqual(self.sm()["reserved"], D("500075.00"))

    def test_rejected_and_vanished_orders_release(self):
        _, r = self.place("BUY", "10", "50000")
        self.fake.orders[r.data["orderId"]]["status"] = "REJECTED"
        self.svc.budget({})
        self.assertEqual(self.sm()["reserved"], D(0))
        _, r = self.place("BUY", "10", "50000")
        del self.fake.orders[r.data["orderId"]]  # 토스에서 찾을 수 없다
        self.svc.budget({})
        self.assertEqual(self.sm()["reserved"], D(0))
        self.assertTrue(any("찾지 못했다" in h["text"] for h in self.state()["history"]))

    def test_partial_fill_that_closed_is_terminal(self):
        _, r = self.place("BUY", "10", "50000")
        oid = r.data["orderId"]
        self.fake.fill(oid, qty=4)
        self.svc.budget({})
        self.assertEqual(len(self.state()["pending"]), 1)  # 미체결 목록에 있다: 진행 중
        self.fake.orders[oid]["_closed"] = True  # 일부만 체결된 채 끝났다(목록이 종료로 옮겨 간다)
        self.svc.budget({})
        self.assertEqual(self.state()["pending"], {})
        self.assertEqual(self.sm()["reserved"], D(0))
        self.assertEqual(B.lucia_qty(self.state(), "005930"), D(4))

    def test_fees_are_estimated_when_the_order_has_none(self):
        self.fake.fee_null = True
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")
        self.assertEqual(self.sm()["open_cost"], D("500075.00"))  # /commissions의 0.015%로 어림
        self.assertTrue(any("수수료 어림" in h["text"] for h in self.state()["history"]))

    def test_us_orders_use_the_fx_at_fill_time(self):
        self.env.settings["lucia_principal_krw"] = "5000000"
        p, _ = self.place("BUY", "2", "190", symbol="AAPL")
        # 준비 때 환율 1,400원 × $380 = 532,000원에 환율 여유 2%·수수료 0.1%를 얹는다
        self.assertEqual(p.payload["est_krw"], "532000")
        self.assertEqual(p.payload["book_krw"], "543183")
        self.assertEqual(self.sm()["reserved"], D("543183.00"))
        self.fake.fx = "1500.00"
        self.fake.fill(self.last_order())
        self.svc.budget({})
        sm = self.sm()
        self.assertEqual(sm["open_cost"], D("570570.00"))  # ($380 + 수수료 $0.38) × 1,500원
        self.assertEqual(sm["reserved"], D(0))
        self.assertTrue(any("환율 1,500원/USD" in h["text"] for h in self.state()["history"]))
        self.fake.fx = "1450.00"
        self.place("SELL", "2", "200", symbol="AAPL")
        self.fake.fill(self.last_order())
        self.svc.budget({})
        self.assertEqual(self.sm()["realized"], D("8850.00"))  # ($400 − $0.40) × 1,450 − 570,570
        self.assertEqual(self.state()["positions"], {})


class ModifyTest(BookBase):
    def test_modify_moves_the_reservation_to_the_new_order_id(self):
        _, r = self.place("BUY", "10", "50000")
        old = r.data["orderId"]
        p = self.act.prepare_modify({"order_id": old, "price": "55000"}, Ctx())
        self.assertEqual((p.payload["book"], p.payload["book_krw"]), ("lucia", "550083"))
        self.assertIn("루시아 가용 금액 499,925원 → 정정 뒤 449,917원(예약 500,075원 → 550,083원: 수수료 0.015% 포함)", "\n".join(p.lines))
        out = self.act.commit("toss.order_modify", p.payload, Ctx(self.aid()))
        new = out.data["orderId"]
        entry = list(self.state()["pending"].values())[0]
        self.assertEqual((entry["order_id"], entry["reserved_krw"]), (new, "550083.00"))
        self.assertEqual(self.avail(), D("449917.00"))
        self.fake.fill(new)  # 새 번호가 체결된다
        self.svc.budget({})
        self.assertEqual(self.sm()["open_cost"], D("550082.00"))  # 550,000 + 수수료 82(82.5는 짝수로 반올림)
        self.assertEqual(B.lucia_qty(self.state(), "005930"), D(10))
        self.assertEqual(self.sm()["reserved"], D(0))

    def test_raising_a_pending_buy_beyond_the_budget_is_refused(self):
        _, r = self.place("BUY", "10", "60000")  # 600,000원
        self.place("BUY", "5", "60000")  # 300,000원: 가용 100,000원
        e = self.refused("lucia_budget_exceeded", self.act.prepare_modify, {"order_id": r.data["orderId"], "price": "90000"}, Ctx())
        self.assertIn("가용 99,865원", e.message)  # 1,000,000 − (600,000 + 300,000) − 수수료 예약 135
        self.act.prepare_modify({"order_id": r.data["orderId"], "price": "65000"}, Ctx())  # +50,000원은 된다

    def test_modifying_a_buy_the_owner_made_cannot_raise_it(self):
        with self.fake.lock:
            oid = self.fake._new_order({"symbol": "005930", "side": "BUY", "orderType": "LIMIT", "quantity": "10", "price": "50000"}, None)
        self.refused("lucia_untracked_buy", self.act.prepare_modify, {"order_id": oid, "price": "55000"}, Ctx())
        p = self.act.prepare_modify({"order_id": oid, "price": "49000"}, Ctx())  # 내리는 것은 된다
        self.assertEqual(p.payload["book"], "owner")

    def test_partly_filled_lucia_order_cannot_be_modified(self):
        _, r = self.place("BUY", "10", "50000")
        oid = r.data["orderId"]
        self.fake.fill(oid, qty=4)  # 정정하면 새 번호의 체결·수량이 어떻게 이어지는지 문서에 없다: 취소하고 새로 낸다
        e = self.refused("lucia_partial_modify", self.act.prepare_modify, {"order_id": oid, "price": "55000", "quantity": "6"}, Ctx())
        self.assertIn("4주 체결", e.message)
        c = self.act.prepare_cancel({"order_id": oid}, Ctx())  # 취소는 된다
        self.assertEqual(c.payload["book"], "lucia")

    def test_order_replaced_outside_is_relinked_when_unambiguous(self):
        _, r = self.place("BUY", "10", "50000")
        old = r.data["orderId"]
        with self.fake.lock:  # 사용자가 앱에서 정정했다
            reply = self.fake._modify_order(old, {"orderType": "LIMIT", "quantity": "10", "price": "52000"})
        new = reply[2]["result"]["orderId"]
        self.svc.budget({})
        entry = list(self.state()["pending"].values())[0]
        self.assertEqual((entry["order_id"], entry["reserved_krw"]), (new, "520078.00"))  # 520,000 + 수수료 0.015%

    def test_relinked_lucia_sell_keeps_its_quantity_locked(self):
        # 실제 토스는 국내 지정가 수량 주문에도 orderAmount(수량 × 가격)를 채운다(2026-11-27 운영). 이어 붙일 때 그걸로 금액 주문이라
        # 보면 수량이 지워져, 이미 팔려고 내 둔 수량이 풀린 것처럼 셈된다.
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")
        self.fake.auto_fill = False
        _, r = self.place("SELL", "10", "60000")
        old = r.data["orderId"]
        self.assertIsNotNone(self.fake.orders[old]["orderAmount"], "가짜 서버가 실제처럼 orderAmount를 채운다")
        with self.fake.lock:  # 사용자가 앱에서 정정했다
            reply = self.fake._modify_order(old, {"orderType": "LIMIT", "quantity": "10", "price": "61000"})
        new = reply[2]["result"]["orderId"]
        self.svc.budget({})
        entry = list(self.state()["pending"].values())[0]
        self.assertEqual((entry["order_id"], entry["qty"], entry["amount"]), (new, "10", None))
        self.assertEqual(B.lucia_sellable(self.state(), "005930"), Decimal(0))
        self.refused("lucia_qty_exceeded", self.prep, "SELL", "1", "62000")
        self.assertNotIn("$", self.svc.budget({}).text)


class SellTest(BookBase):
    def test_lucia_cannot_sell_more_than_its_share_and_owner_shares_need_from_owner(self):
        self.fake.held["005930"] = D(10)  # 원래 가진 주식 10주
        e = self.refused("lucia_qty_exceeded", self.prep, "SELL", "5", "70000")
        self.assertIn("루시아 몫은 0주", e.message)
        self.assertIn("from_owner=true", e.message)
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")  # 루시아 10주(전체 20주)
        self.refused("lucia_qty_exceeded", self.prep, "SELL", "11", "60000")
        self.assertIn("루시아 몫 매도", "\n".join(self.prep("SELL", "10", "60000").lines))

    def test_owner_sell_is_allowed_with_a_card_but_not_credited(self):
        self.fake.held["005930"] = D(10)
        p = self.prep("SELL", "10", "60000", from_owner=True)
        self.assertEqual(p.payload["book"], "owner")
        self.assertIn("내 주식(루시아 몫 아님)", "\n".join(p.lines))
        self.assertNotIn("루시아 몫 매도", "\n".join(p.lines))
        self.fake.auto_fill = True
        out = self.act.commit("toss.order_place", p.payload, Ctx(self.aid()))
        self.assertNotIn("루시아 가용", out.text)
        self.assertEqual(self.state()["pending"], {})
        sm = self.sm()
        self.assertEqual((sm["realized"], sm["available"]), (D(0), D("1000000.00")))
        self.assertEqual(self.fake.held["005930"], D(0))

    def test_owner_sell_cannot_eat_into_the_lucia_share(self):
        self.fake.held["005930"] = D(10)
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")  # 전체 20주 중 루시아 10주
        e = self.refused("owner_qty_exceeded", self.prep, "SELL", "15", "60000", from_owner=True)
        self.assertIn("내 주식은 10주뿐", e.message)
        self.prep("SELL", "10", "60000", from_owner=True)

    def test_a_pending_sell_holds_the_quantity(self):
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")
        self.fake.auto_fill = False
        _, r = self.place("SELL", "6", "60000")
        e = self.refused("lucia_qty_exceeded", self.prep, "SELL", "6", "60000")
        self.assertIn("그중 6주는 이미 매도 주문 중", e.message)
        self.prep("SELL", "4", "60000")
        self.fake.fill(r.data["orderId"], qty=3)  # 일부 체결: 받은 돈이 실현 손익에 들어간다
        self.svc.budget({})
        self.assertEqual(B.lucia_qty(self.state(), "005930"), D(7))
        # 3주 × 60,000 = 180,000 − 수수료 27 − 세금 270 = 179,703 받고, 원가는 500,075 × 3/10 = 150,022.5
        self.assertEqual(self.sm()["realized"], D("29680.50"))
        self.assertEqual(self.state()["positions"]["005930"]["cost_krw"], "350052.50")

    def test_amount_sell_needs_from_owner(self):
        self.env.settings["allow_market_orders"] = True
        self.fake.held["AAPL"] = D(3)
        self.refused("bad_params", self.act.prepare_place, {"symbol": "AAPL", "side": "SELL", "order_type": "MARKET",
                                                            "order_amount": "100"}, Ctx())


class DriftTest(BookBase):
    def test_owner_selling_in_the_app_clamps_the_share_after_a_confirmation(self):
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")
        before = self.avail()
        self.fake.held["005930"] = D(4)  # 사용자가 앱에서 6주를 팔았다
        self.svc.budget({})
        self.assertEqual(B.lucia_qty(self.state(), "005930"), D(10))  # 한 번 더 본다(보유 조회가 늦은 것일 수 있다)
        self.later(seconds=61)
        out = self.svc.budget({})
        st = self.state()
        self.assertEqual(B.lucia_qty(st, "005930"), D(4))
        self.assertEqual(st["positions"]["005930"]["cost_krw"], "200030.00")
        self.assertEqual(self.sm()["realized"], D("-300045.00"))  # 없어진 원가는 실현 손실
        self.assertEqual(self.avail(), before)  # 가용 금액은 그대로
        self.assertIn("실제 보유(4주)가 루시아 몫(10주)보다 적어", out.text)

    def test_no_clamp_while_a_sell_is_in_flight_or_when_holdings_recover(self):
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")
        self.fake.auto_fill = False
        self.place("SELL", "10", "60000")
        self.fake.held["005930"] = D(0)
        self.svc.budget({})
        self.later(seconds=120)
        self.svc.budget({})
        self.assertEqual(B.lucia_qty(self.state(), "005930"), D(10))  # 팔겠다고 낸 주문이 있으면 건너뛴다
        self.fake.held["005930"] = D(10)
        self.fake.orders[self.last_order()]["status"] = "CANCELED"
        self.svc.budget({})
        self.assertEqual(self.state()["drift_seen"], {})


    def test_no_clamp_when_holdings_come_back_empty(self):
        # 조회는 됐지만 목록이 비었다(받다 만 응답일 수 있다): 몫을 줄이지 않는다.
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")
        self.fake.held.clear()
        self.svc.budget({})
        self.later(seconds=120)
        self.svc.budget({})
        self.assertEqual(B.lucia_qty(self.state(), "005930"), D(10))


class UnknownResultTest(BookBase):
    def test_unknown_buy_keeps_a_reservation_and_is_found_later(self):
        self.fake.drop_orders = 5  # 접수는 됐지만 응답이 계속 사라진다
        p = self.prep("BUY", "10", "50000")
        e = self.refused("unknown_result", self.act.commit, "toss.order_place", p.payload, Ctx(self.aid()))
        self.assertIn("toss.orders", e.message)
        entry = list(self.state()["pending"].values())[0]
        self.assertTrue(entry["unknown"])
        self.assertIsNone(entry["order_id"])
        self.assertEqual(self.sm()["reserved"], D("500075.00"))  # 모르는 동안에도 예약은 잡혀 있다
        self.refused("lucia_budget_exceeded", self.prep, "BUY", "11", "50000")
        self.fake.drop_orders = 0
        oid = list(self.fake.orders)[0]
        self.svc.budget({})  # 정산이 미체결 목록에서 같은 주문을 하나 찾는다
        entry = list(self.state()["pending"].values())[0]
        self.assertEqual((entry["order_id"], entry["unknown"]), (oid, False))
        self.fake.fill(oid)
        self.svc.budget({})
        self.assertEqual(self.sm()["open_cost"], D("500075.00"))
        self.assertEqual(self.state()["pending"], {})

    def test_unknown_buy_is_ruled_out_only_by_complete_lists_after_the_grace_time(self):
        self.fake.in_progress_orders = 10  # 토스는 접수하지 않았다(처리 중 응답만)
        p = self.prep("BUY", "10", "50000")
        self.refused("unknown_result", self.act.commit, "toss.order_place", p.payload, Ctx(self.aid()))
        self.later(minutes=14)
        self.svc.budget({})
        self.assertEqual(self.sm()["reserved"], D("500075.00"))  # 유예(15분) 전에는 풀지 않는다
        self.later(hours=5)
        self.fake.closed_has_next = True  # 종료 목록에 쪽이 더 있다: 불완전해서 "없다"고 말할 수 없다
        out = self.svc.budget({})
        self.assertEqual(self.sm()["reserved"], D("500075.00"))
        self.assertIn("확인되지 않은 주문 1건", out.text)
        self.assertEqual(len(out.data["unresolved"]), 1)
        self.fake.closed_has_next = False  # 완전한 목록에 닮은 주문이 없다
        self.svc.budget({})
        self.assertEqual(self.sm()["reserved"], D(0))
        self.assertEqual(self.state()["pending"], {})
        self.assertTrue(any("없음을 확인" in h["text"] for h in self.state()["history"]))
        self.assertNotIn("확인되지 않은 주문", self.svc.budget({}).text)

    def test_ambiguous_candidates_are_not_adopted(self):
        self.fake.drop_orders = 5
        p = self.prep("BUY", "10", "50000")
        self.refused("unknown_result", self.act.commit, "toss.order_place", p.payload, Ctx(self.aid()))
        with self.fake.lock:  # 같은 종목·방향·수량·가격의 다른 주문이 하나 더 있다
            self.fake._new_order({"symbol": "005930", "side": "BUY", "orderType": "LIMIT", "quantity": "10", "price": "50000"}, None)
        self.svc.budget({})
        self.assertTrue(list(self.state()["pending"].values())[0]["unknown"])
        self.later(hours=6)  # 시간이 지나도 모호한 채로는 풀지 않는다
        self.svc.budget({})
        self.assertTrue(list(self.state()["pending"].values())[0]["unknown"])
        self.assertEqual(self.sm()["reserved"], D("500075.00"))


class ConditionalBookTest(BookBase):
    def cond(self, **kw):
        params = {"symbol": "005930", "type": "SINGLE", "quantity": "10", "order_type": "LIMIT", "expire_date": "2026-12-31",
                  "first": {"side": "BUY", "trigger_price": "68000", "order_price": "68100"}}
        params.update(kw)
        p = self.act.prepare_conditional_place(params, Ctx())
        return p, self.act.commit("toss.conditional_order_place", p.payload, Ctx(self.aid()))

    def test_conditional_buy_reserves_until_it_triggers_and_fills(self):
        p, r = self.cond()
        cid = r.data["conditionalOrderId"]
        self.assertEqual((p.payload["book"], p.payload["book_krw"]), ("lucia", "681103"))  # 681,000 + 수수료 0.015%(올림)
        self.assertIn("루시아 가용 금액 1,000,000원 → 주문 뒤 318,897원", "\n".join(p.lines))
        self.assertEqual(self.sm()["reserved"], D("681103.00"))
        self.refused("lucia_budget_exceeded", self.prep, "BUY", "5", "70000")  # 발동 전에도 돈은 묶여 있다
        oid = self.fake.trigger_cond(cid)
        self.svc.budget({})
        keys = sorted(self.state()["pending"])
        self.assertEqual(keys, [r.data["clientOrderId"], "t-" + oid])
        self.assertEqual(self.sm()["reserved"], D("681103.00"))  # 예약은 자식 주문이 이어받는다(두 번 세지 않는다)
        self.fake.fill(oid)
        self.fake.cond[cid]["status"] = "COMPLETED"
        self.svc.budget({})
        sm = self.sm()
        self.assertEqual((sm["reserved"], sm["open_cost"]), (D(0), D("681102.00")))  # 681,000 + 실제 수수료 102(예약은 올림 681,103)
        self.assertEqual(self.state()["pending"], {})
        self.assertEqual(B.lucia_qty(self.state(), "005930"), D(10))

    def test_cancelling_an_untriggered_conditional_buy_releases_it(self):
        _, r = self.cond()
        c = self.act.prepare_conditional_cancel({"conditional_order_id": r.data["conditionalOrderId"]}, Ctx())
        self.assertEqual(c.payload["book"], "lucia")
        self.act.commit("toss.conditional_order_cancel", c.payload, Ctx(self.aid()))
        self.assertEqual(self.sm()["reserved"], D(0))
        self.assertEqual(self.state()["pending"], {})

    def test_expired_conditional_buy_releases_on_reconcile(self):
        _, r = self.cond()
        self.fake.cond[r.data["conditionalOrderId"]]["status"] = "EXPIRED"
        self.svc.budget({})
        self.assertEqual(self.sm()["reserved"], D(0))
        _, r = self.cond()
        del self.fake.cond[r.data["conditionalOrderId"]]  # 찾을 수 없다
        self.svc.budget({})
        self.assertEqual(self.sm()["reserved"], D(0))

    def test_conditional_with_every_leg_canceled_is_over(self):
        _, r = self.cond()
        self.fake.cond[r.data["conditionalOrderId"]]["first"]["status"] = "CANCELED"  # 최상위 상태에는 CANCELED가 없다
        self.svc.budget({})
        self.assertEqual(self.sm()["reserved"], D(0))
        self.assertEqual(self.state()["pending"], {})

    def test_conditional_sell_is_limited_to_the_lucia_share_and_holds_it(self):
        sell = {"side": "SELL", "trigger_price": "75000", "order_price": "74900"}
        self.refused("lucia_qty_exceeded", self.act.prepare_conditional_place,
                     {"symbol": "005930", "quantity": "10", "expire_date": "2026-12-31", "first": sell}, Ctx())
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")
        self.fake.auto_fill = False
        p, r = self.cond(first=sell)
        self.assertEqual(p.payload["book"], "lucia")
        self.assertEqual(p.payload["book_krw"], "0")
        self.assertEqual(list(self.state()["pending"].values())[0]["sell_qty"], "10")
        self.refused("lucia_qty_exceeded", self.prep, "SELL", "1", "60000")  # 10주가 조건 매도에 묶였다
        oid = self.fake.trigger_cond(r.data["conditionalOrderId"])
        self.fake.fill(oid)
        self.fake.cond[r.data["conditionalOrderId"]]["status"] = "COMPLETED"
        self.svc.budget({})
        self.assertEqual(self.state()["positions"], {})
        self.assertGreater(self.sm()["realized"], 0)  # 74,900원에 팔았다: 749,000 − 수수료·세금
        self.assertEqual(self.state()["pending"], {})

    def test_conditional_sell_of_owner_shares_needs_from_owner_and_is_not_tracked(self):
        self.fake.held["005930"] = D(10)
        sell = {"side": "SELL", "trigger_price": "75000", "order_price": "74900"}
        params = {"symbol": "005930", "quantity": "10", "expire_date": "2026-12-31", "first": sell}
        self.refused("lucia_qty_exceeded", self.act.prepare_conditional_place, params, Ctx())
        p = self.act.prepare_conditional_place(dict(params, from_owner=True), Ctx())
        self.assertEqual(p.payload["book"], "owner")
        self.act.commit("toss.conditional_order_place", p.payload, Ctx(self.aid()))
        self.assertEqual(self.state()["pending"], {})
        self.refused("bad_params", self.act.prepare_conditional_place, dict(params, from_owner=True, first=dict(sell, side="BUY")), Ctx())

    def test_oto_buy_then_sell_round_trip(self):
        sell = {"side": "SELL", "trigger_price": "75000", "order_price": "74900"}
        p, r = self.cond(type="OTO", second=sell)
        cid = r.data["conditionalOrderId"]
        self.assertEqual(p.payload["book_krw"], "681103")
        self.assertEqual(list(self.state()["pending"].values())[0]["sell_qty"], "0")  # 둘째 조건은 첫째가 채워진 뒤의 주식
        o1 = self.fake.trigger_cond(cid, "first")
        self.fake.fill(o1)
        self.svc.budget({})
        self.assertEqual(B.lucia_qty(self.state(), "005930"), D(10))
        o2 = self.fake.trigger_cond(cid, "second")
        self.fake.fill(o2)
        self.fake.cond[cid]["status"] = "COMPLETED"
        self.svc.budget({})
        self.assertEqual(self.state()["positions"], {})
        self.assertGreater(self.sm()["realized"], 0)
        self.assertEqual(self.state()["pending"], {})

    def test_unknown_conditional_registration_is_found(self):
        orig = self.svc.client.http.request

        def lost(method, url, **kw):
            real = orig(method, url, **kw)
            if method == "POST" and url.endswith("/conditional-orders"):
                raise AddonError("network", "timed out")
            return real

        self.svc.client.http.request = lost
        params = {"symbol": "005930", "type": "SINGLE", "quantity": "10", "order_type": "LIMIT", "expire_date": "2026-12-31",
                  "first": {"side": "BUY", "trigger_price": "68000", "order_price": "68100"}}
        p = self.act.prepare_conditional_place(params, Ctx())
        self.refused("unknown_result", self.act.commit, "toss.conditional_order_place", p.payload, Ctx(self.aid()))
        self.svc.client.http.request = orig
        self.assertEqual(self.sm()["reserved"], D("681103.00"))
        self.svc.budget({})
        entry = list(self.state()["pending"].values())[0]
        self.assertEqual((entry["cond_id"], entry["unknown"]), (list(self.fake.cond)[0], False))


class PersistenceTest(BookBase):
    def test_book_survives_a_restart(self):
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")
        self.fake.auto_fill = False
        self.place("BUY", "4", "50000")  # 진행 중인 주문도
        again = make_service(self.fake, self.tmp.name, lucia_principal_krw=self.PRINCIPAL, max_order_krw="100000000",
                             daily_max_krw="100000000")
        st = again.svc.book.snapshot()
        self.assertEqual(B.lucia_qty(st, "005930"), D(10))
        self.assertEqual(B.available(st, D(self.PRINCIPAL)), D("299895.00"))  # 1,000,000 − 500,075 − 예약 200,030
        self.assertEqual(len(st["pending"]), 1)
        self.assertEqual(sorted(os.listdir(self.tmp.name)).count("lucia_book.json"), 1)
        self.assertNotIn("lucia_book.json.tmp", os.listdir(self.tmp.name))
        self.assertEqual(again.svc.budget({}).data["available_krw"], "299895.00")

    def test_unreadable_book_blocks_money_instead_of_resetting(self):
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")
        with open(os.path.join(self.tmp.name, "lucia_book.json"), "w", encoding="utf-8") as f:
            f.write("{not json")
        self.refused("book_unreadable", self.prep, "BUY", "1", "50000")
        self.refused("book_unreadable", self.svc.budget, {})

    def test_history_is_capped(self):
        with self.svc.book.txn() as st:
            for i in range(250):
                B.log(st, self.env.now_box["now"], "x", "내역 %d" % i)
        hist = self.state()["history"]
        self.assertEqual((len(hist), hist[0]["text"], hist[-1]["text"]), (200, "내역 50", "내역 249"))

    def test_book_file_is_json_with_string_amounts(self):
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")
        with open(os.path.join(self.tmp.name, "lucia_book.json"), encoding="utf-8") as f:
            data = json.load(f)
        self.assertEqual(data["positions"]["005930"], {"qty": "10", "cost_krw": "500075.00", "currency": "KRW"})
        self.assertEqual(data["realized_krw"], "0.00")


class ReadToolsTest(BookBase):
    def test_budget_text_and_data(self):
        self.fake.auto_fill = True
        self.place("BUY", "10", "50000")
        r = self.svc.budget({})
        self.assertIn("루시아 몫 — 원금 상한 1,000,000원", r.text)
        self.assertIn("가용 499,925원", r.text)
        self.assertIn("005930 10주 · 원가 500,075원 · 현재 평가 약 700,000원", r.text)  # 시세는 /prices 한 번
        self.assertIn("최근 내역", r.text)
        self.assertEqual((r.data["principal_krw"], r.data["available_krw"], r.data["open_cost_krw"]), ("1000000.00", "499925.00", "500075.00"))
        self.assertEqual(r.data["positions"][0]["value_krw"], "700000.00")
        self.assertLess(len(r.text), 6000)
        json.dumps(r.data)

    def test_budget_without_anything_makes_no_network_call(self):
        r = self.svc.budget({})
        self.assertIn("가용 1,000,000원", r.text)
        self.assertEqual(self.fake.calls, [])

    def test_read_tools_still_answer_when_reconcile_fails(self):
        _, r = self.place("BUY", "10", "50000")
        orig = self.fake._dispatch

        def dispatch(method, path, query, body):
            if path.startswith("/api/v1/orders/"):
                from fake_toss import _Bad
                raise _Bad(500, "internal-error")
            return orig(method, path, query, body)

        self.fake._dispatch = dispatch
        out = self.svc.orders({})
        self.assertIn("루시아 몫 정산을 하지 못했다", out.text)
        self.refused("internal_error", self.svc.budget, {})  # 정확해야 하는 도구는 오류로 알린다
        self.refused("internal_error", self.prep, "BUY", "1", "50000")  # 돈 동작도 정산 없이는 열지 않는다


if __name__ == "__main__":
    unittest.main()
