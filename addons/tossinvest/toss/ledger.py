"""하루 장부: 오늘(KST) 실행한 주문 금액(원)의 합계를 데이터 디렉터리의 JSON 파일에 남긴다.

- 한도(하루 합계)는 이 장부로 센다. 준비 단계에서 보고, 실행 단계에서 다시 본다(카드 둘을 잇달아 승인할 수 있다).
- 성공한 실행만 적는다. 같은 승인 id는 한 번만 적고, 다시 실행해도 보내지 않게 결과 id를 남긴다.
- 쓰기는 잠금 + 임시 파일 뒤 교체(os.replace)로 한다. 읽을 수 없는 파일은 한도를 세지 못하므로 돈 동작을 막는다.
- 날짜가 지난 칸은 14일 뒤 지운다.
"""

import json
import os
import threading
from decimal import Decimal

from lucia_addon import AddonError

from .client import now_kst

KEEP_DAYS = 14


class Ledger:
    def __init__(self, path, now=now_kst):
        self.path = path
        self._now = now
        self._lock = threading.Lock()

    def today(self):
        return self._now().strftime("%Y-%m-%d")

    def _load(self):
        try:
            with open(self.path, encoding="utf-8") as f:
                data = json.load(f)
        except FileNotFoundError:
            return {"days": {}}
        except (OSError, ValueError) as e:
            raise AddonError(
                "ledger_unreadable",
                "하루 장부(%s)를 읽지 못해 한도를 셀 수 없다: %s. 파일을 확인한 뒤 고치거나 지워야 주문할 수 있다"
                % (self.path, e)) from None
        if not isinstance(data, dict) or not isinstance(data.get("days"), dict):
            raise AddonError("ledger_unreadable", "하루 장부(%s)의 모양이 올바르지 않아 한도를 셀 수 없다" % self.path)
        return data

    def _save(self, data):
        tmp = self.path + ".tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, indent=1)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, self.path)

    def total_today(self):
        """오늘 실행한 금액(원) 합계."""
        with self._lock:
            day = self._load()["days"].get(self.today())
        return Decimal(day["total_krw"]) if day else Decimal(0)

    def find(self, action_id):
        """이 승인 id로 이미 실행한 기록(없으면 None). 오늘·어제 칸을 본다(자정을 넘긴 재실행 대비)."""
        with self._lock:
            days = self._load()["days"]
        for day in days.values():
            for e in day.get("entries", []):
                if e.get("action") == action_id:
                    return e
        return None

    def record(self, action_id, kind, symbol, krw, result_id=None):
        """성공한 실행을 적는다. 이미 있는 승인 id면 적지 않고 False."""
        krw = Decimal(krw)
        with self._lock:
            data = self._load()
            for day in data["days"].values():
                if any(e.get("action") == action_id for e in day.get("entries", [])):
                    return False
            key = self.today()
            day = data["days"].setdefault(key, {"total_krw": "0", "entries": []})
            day["entries"].append({
                "action": action_id, "kind": kind, "symbol": symbol, "krw": str(krw),
                "result_id": result_id, "at": self._now().isoformat(timespec="seconds")})
            day["total_krw"] = str(Decimal(day["total_krw"]) + krw)
            for old in sorted(data["days"])[:-KEEP_DAYS]:
                del data["days"][old]
            self._save(data)
        return True
