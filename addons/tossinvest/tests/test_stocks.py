import json
import os
import tempfile
import unittest
from datetime import timedelta

from lucia_addon import AddonError

from fake_toss import UNIVERSE, FakeToss
from helpers import make_service
from toss.stocks import MARKETS


class StockSearchTest(unittest.TestCase):
    def setUp(self):
        self.fake = FakeToss().start()
        self.addCleanup(self.fake.stop)
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.env = make_service(self.fake, self.tmp.name)
        self.svc = self.env.svc
        self.cache = os.path.join(self.tmp.name, "stocks.json")

    def fetches(self):
        return len(self.fake.calls_to("GET", "/api/v1/stocks/all"))

    def test_first_search_fetches_all_markets_and_writes_cache(self):
        r = self.svc.stock_search({"query": "삼성전자"})
        self.assertEqual(self.fetches(), len(MARKETS))  # market 파라미터가 필수라 시장마다 한 번
        markets = sorted(c["query"]["market"] for c in self.fake.calls_to("GET", "/api/v1/stocks/all"))
        self.assertEqual(markets, sorted(UNIVERSE))
        self.assertIn("삼성전자 (005930) · KOSPI · 주식", r.text)
        self.assertEqual(r.data[0]["symbol"], "005930")
        with open(self.cache, encoding="utf-8") as f:
            data = json.load(f)
        self.assertEqual(data["date"], "2026-11-27")
        self.assertEqual(data["failed"], [])
        self.assertTrue(any(row["s"] == "AAPL" and row["m"] == "NASDAQ" for row in data["rows"]))  # 시장을 행마다 남긴다
        # STOCK_ALL은 초당 1번이라 호출 사이를 기다린다
        self.assertGreaterEqual(len([s for s in self.env.clock.sleeps if abs(s - 1.0) < 1e-6]), len(MARKETS) - 1)

    def test_same_day_uses_cache(self):
        self.svc.stock_search({"query": "삼성"})
        self.svc.stock_search({"query": "카카오"})
        self.assertEqual(self.fetches(), len(MARKETS))

    def test_cache_survives_restart_same_day(self):
        self.svc.stock_search({"query": "삼성"})
        again = make_service(self.fake, self.tmp.name)
        again.svc.stock_search({"query": "애플"})
        self.assertEqual(self.fetches(), len(MARKETS))

    def test_next_day_refetches(self):
        self.svc.stock_search({"query": "삼성"})
        self.env.now_box["now"] += timedelta(days=1)
        self.svc.stock_search({"query": "삼성"})
        self.assertEqual(self.fetches(), 2 * len(MARKETS))

    def test_refresh_forces_fetch(self):
        self.svc.stock_search({"query": "삼성"})
        self.svc.stock_search({"query": "삼성", "refresh": True})
        self.assertEqual(self.fetches(), 2 * len(MARKETS))

    def test_ranking_exact_prefix_substring(self):
        text = self.svc.stock_search({"query": "삼성전자"}).text.splitlines()
        self.assertTrue(text[0].startswith("삼성전자 (005930)"))  # 이름 일치가 먼저
        self.assertTrue(text[1].startswith("삼성전자우 (005935)"))  # 앞 일치, 우선주 표시
        self.assertIn("우선주", text[1])
        by_symbol = self.svc.stock_search({"query": "aapl"}).data
        self.assertEqual(by_symbol[0]["symbol"], "AAPL")  # 티커는 대소문자 무시
        sub = self.svc.stock_search({"query": "프로"}).data
        self.assertEqual([d["symbol"] for d in sub], ["247540"])  # 부분 일치
        spaced = self.svc.stock_search({"query": "코 카 콜라"}).data
        self.assertEqual(spaced[0]["symbol"], "KO")  # 공백 무시

    def test_market_filter_and_limit(self):
        us = self.svc.stock_search({"query": "e", "market": "US"}).data
        self.assertTrue(all(d["market"] in ("NYSE", "NASDAQ", "AMEX", "US_ETC") for d in us))
        kr = self.svc.stock_search({"query": "삼성", "market": "KOSPI", "limit": 1})
        self.assertEqual(len(kr.data), 1)
        self.assertIn("개 중 1개만", kr.text)

    def test_no_match_message(self):
        r = self.svc.stock_search({"query": "없는종목"})
        self.assertEqual(r.data, [])
        self.assertIn("맞는 종목이 없다", r.text)

    def test_partial_failure_is_kept_and_retried_after_an_hour(self):
        self.fake.fail_markets = {"NYSE"}
        r = self.svc.stock_search({"query": "삼성"})
        self.assertIn("일부 시장을 받지 못했다: NYSE", r.text)
        self.assertEqual(self.fetches(), len(MARKETS))
        self.fake.fail_markets = set()
        self.svc.stock_search({"query": "삼성"})
        self.assertEqual(self.fetches(), len(MARKETS))  # 1시간 안에는 다시 받지 않는다
        self.env.now_box["now"] += timedelta(hours=1, minutes=1)
        r = self.svc.stock_search({"query": "코카"})
        self.assertEqual(r.data[0]["symbol"], "KO")
        self.assertEqual(self.fetches(), 2 * len(MARKETS))

    def test_stale_cache_is_used_when_refresh_fails(self):
        self.svc.stock_search({"query": "삼성"})
        self.env.now_box["now"] += timedelta(days=1)
        self.fake.ip_blocked = True
        r = self.svc.stock_search({"query": "삼성"})
        self.assertIn("2026-11-27 캐시를 썼다", r.text)
        self.assertEqual(r.data[0]["symbol"], "005930")

    def test_no_cache_and_failure_raises(self):
        self.fake.ip_blocked = True
        with self.assertRaises(AddonError) as cm:
            self.svc.stock_search({"query": "삼성"})
        self.assertEqual(cm.exception.code, "ip_not_allowed")

    def test_corrupt_cache_is_refetched(self):
        with open(self.cache, "w", encoding="utf-8") as f:
            f.write("{broken")
        r = self.svc.stock_search({"query": "삼성"})
        self.assertEqual(r.data[0]["symbol"], "005930")
        self.assertEqual(self.fetches(), len(MARKETS))
        with open(self.cache, encoding="utf-8") as f:
            json.load(f)  # 다시 쓴 파일은 올바르다

    def test_lookup_does_not_touch_network(self):
        self.assertIsNone(self.svc.stocks.lookup("005930"))
        self.assertEqual(self.fetches(), 0)
        self.svc.stock_search({"query": "삼성"})
        self.assertEqual(self.svc.stocks.name_of("005930"), "삼성전자")

    def test_bad_params(self):
        with self.assertRaises(AddonError):
            self.svc.stock_search({})
        with self.assertRaises(AddonError):
            self.svc.stock_search({"query": "삼성", "limit": 100})


if __name__ == "__main__":
    unittest.main()
