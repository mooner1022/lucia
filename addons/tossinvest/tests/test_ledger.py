import json
import os
import tempfile
import threading
import unittest
from datetime import datetime, timedelta
from decimal import Decimal

from lucia_addon import AddonError

from toss.client import KST
from toss.ledger import Ledger


class LedgerTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.path = os.path.join(self.tmp.name, "ledger.json")
        self.now = datetime(2026, 11, 27, 10, 0, tzinfo=KST)
        self.ledger = Ledger(self.path, now=lambda: self.now)

    def test_empty(self):
        self.assertEqual(self.ledger.total_today(), Decimal(0))
        self.assertIsNone(self.ledger.find("a1"))

    def test_record_and_total(self):
        self.assertTrue(self.ledger.record("a1", "order_place", "005930", "700000", result_id="o1"))
        self.assertTrue(self.ledger.record("a2", "order_place", "AAPL", "1500000"))
        self.assertEqual(self.ledger.total_today(), Decimal(2200000))
        self.assertEqual(self.ledger.find("a1")["result_id"], "o1")
        # 새 인스턴스(프로세스 재시작)도 같은 값을 본다
        self.assertEqual(Ledger(self.path, now=lambda: self.now).total_today(), Decimal(2200000))

    def test_same_action_is_recorded_once(self):
        self.assertTrue(self.ledger.record("a1", "order_place", "005930", "700000"))
        self.assertFalse(self.ledger.record("a1", "order_place", "005930", "700000"))
        self.assertEqual(self.ledger.total_today(), Decimal(700000))

    def test_keyed_by_kst_date(self):
        self.now = datetime(2026, 11, 27, 23, 59, tzinfo=KST)
        self.ledger.record("a1", "order_place", "005930", "100")
        self.now = datetime(2026, 11, 28, 0, 1, tzinfo=KST)
        self.assertEqual(self.ledger.total_today(), Decimal(0))  # 자정(KST)이 지나면 새 칸
        self.ledger.record("a2", "order_place", "005930", "50")
        self.assertEqual(self.ledger.total_today(), Decimal(50))
        # 어제 승인 id도 찾는다(자정을 넘긴 재실행이 두 번 나가지 않게)
        self.assertIsNotNone(self.ledger.find("a1"))
        # UTC로 같은 날이어도 KST 날짜로 센다
        self.now = datetime(2026, 11, 27, 16, 0, tzinfo=KST).astimezone(KST)
        self.assertEqual(self.ledger.today(), "2026-11-27")

    def test_old_days_are_pruned(self):
        for i in range(20):
            self.now = datetime(2026, 11, 1, 10, 0, tzinfo=KST) + timedelta(days=i)
            self.ledger.record("a%d" % i, "order_place", "005930", "1")
        with open(self.path, encoding="utf-8") as f:
            days = json.load(f)["days"]
        self.assertEqual(len(days), 14)

    def test_corrupt_file_blocks_instead_of_resetting(self):
        with open(self.path, "w", encoding="utf-8") as f:
            f.write("{not json")
        with self.assertRaises(AddonError) as cm:
            self.ledger.total_today()
        self.assertEqual(cm.exception.code, "ledger_unreadable")
        with self.assertRaises(AddonError):
            self.ledger.record("a1", "order_place", "005930", "1")

    def test_threads_do_not_lose_updates(self):
        def work(i):
            self.ledger.record("t%d" % i, "order_place", "005930", "10")

        threads = [threading.Thread(target=work, args=(i,)) for i in range(20)]
        [t.start() for t in threads]
        [t.join() for t in threads]
        self.assertEqual(self.ledger.total_today(), Decimal(200))

    def test_no_temp_file_left(self):
        self.ledger.record("a1", "order_place", "005930", "1")
        self.assertEqual(sorted(os.listdir(self.tmp.name)), ["ledger.json"])


if __name__ == "__main__":
    unittest.main()
