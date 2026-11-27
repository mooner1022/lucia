"""종목 색인: `GET /api/v1/stocks/all`을 하루 한 번 받아 데이터 디렉터리의 stocks.json에 둔다.

- `/stocks/all`은 시장(market)마다 한 번씩 부르고(코스피·코스닥·KR_ETC·나스닥·뉴욕·AMEX·US_ETC 7번) 초당 1번만 된다.
- 받은 날(KST)이 바뀌면 새로 받는다. 일부 시장만 실패하면 그것만 비운 채 1시간 쓰고 다시 받아 본다.
- 응답(ListedStock)에는 시장·통화·영문명이 없어 질의한 시장을 행마다 남기고, 이름은 한글만 찾는다(티커는 된다).
- 새로 받지 못하면 오래된 캐시를 쓴다. 캐시도 없으면 오류.
"""

import json
import os
import threading
from datetime import datetime, timedelta

from lucia_addon import AddonError

from .client import now_kst
from .util import KR_MARKETS, US_MARKETS, country_of

MARKETS = KR_MARKETS + US_MARKETS
PARTIAL_RETRY = timedelta(hours=1)
# 받기를 이어 가도 소용없는 오류(인증·허용 IP·한도): 바로 멈춘다.
FATAL = {"ip_not_allowed", "bad_credentials", "token_revoked", "invalid_token", "no_credentials", "rate_limited", "network"}


class StockIndex:
    def __init__(self, path, client, now=now_kst):
        self.path = path
        self._client = client
        self._now = now
        self._lock = threading.Lock()  # 메모리 캐시(짧게만 쥔다: 이름 조회가 받는 동안 막히지 않게)
        self._fetch_lock = threading.Lock()  # 받기는 한 번에 하나만
        self._mem = None  # {"date", "fetched_at", "failed", "rows"}
        self._by_symbol = {}

    # ── 캐시 파일 ─────────────────────────────────────────

    def _read_file(self):
        try:
            with open(self.path, encoding="utf-8") as f:
                data = json.load(f)
            if isinstance(data, dict) and isinstance(data.get("rows"), list):
                return data
        except (OSError, ValueError):
            pass
        return None  # 없거나 깨졌으면 새로 받는다(캐시일 뿐이다)

    def _write_file(self, data):
        tmp = self.path + ".tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, separators=(",", ":"))
        os.replace(tmp, self.path)

    def _adopt(self, data):
        self._mem = data
        self._by_symbol = {}
        for r in data["rows"]:
            self._by_symbol.setdefault(r["s"], r)

    def _stale(self, data):
        if data is None:
            return True
        if data.get("date") != self._now().strftime("%Y-%m-%d"):
            return True
        if data.get("failed"):
            try:
                return self._now() - datetime.fromisoformat(data["fetched_at"]) > PARTIAL_RETRY
            except (KeyError, ValueError):
                return True
        return False

    # ── 받기 ──────────────────────────────────────────────

    def _fetch_all(self):
        rows, failed = [], []
        for market in MARKETS:
            try:
                items = self._client.get("/api/v1/stocks/all", "STOCK_ALL", params={"market": market})
            except AddonError as e:
                if e.code in FATAL:
                    raise
                failed.append(market)
                continue
            for it in items or []:
                rows.append({"s": it["symbol"], "n": it.get("name", ""), "m": market,
                             "t": it.get("securityType", ""), "c": bool(it.get("isCommonShare", True))})
        if not rows:
            raise AddonError("unavailable", "종목 목록을 하나도 받지 못했다(실패한 시장: %s)" % ", ".join(failed))
        now = self._now()
        return {"date": now.strftime("%Y-%m-%d"), "fetched_at": now.isoformat(timespec="seconds"),
                "failed": failed, "rows": rows}

    def _current(self):
        """메모리에 있는 캐시, 없으면 파일에서(네트워크 없이). 없으면 None."""
        with self._lock:
            if self._mem is None:
                data = self._read_file()
                if data is not None:
                    self._adopt(data)
            return self._mem

    def ensure(self, force=False):
        """오늘 것이 아니면 새로 받는다. 돌려주는 것은 (행 목록, 안내 글)."""
        with self._fetch_lock:
            data = self._current()
            if not force and not self._stale(data):
                return data["rows"], ""
            try:
                fresh = self._fetch_all()
            except AddonError as e:
                if data is None:
                    raise
                return data["rows"], "새로 받지 못해 %s 캐시를 썼다(%s)" % (data.get("date", "?"), e.message[:80])
            try:
                self._write_file(fresh)
            except OSError:
                pass  # 쓰지 못해도 메모리 캐시로 쓴다
            with self._lock:
                self._adopt(fresh)
            note = "일부 시장을 받지 못했다: %s" % ", ".join(fresh["failed"]) if fresh["failed"] else ""
            return fresh["rows"], note

    def lookup(self, symbol):
        """네트워크 없이 캐시에서 종목 하나(없으면 None)."""
        if self._current() is None:
            return None
        with self._lock:
            return self._by_symbol.get(symbol)

    def name_of(self, symbol):
        row = self.lookup(symbol)
        return row["n"] if row else None

    # ── 찾기 ──────────────────────────────────────────────

    def search(self, query, market=None, limit=10, force=False):
        """이름·코드로 찾는다. 돌려주는 것은 (결과 행, 안내 글, 전체 일치 수)."""
        rows, note = self.ensure(force=force)
        q = query.strip().casefold()
        qc = q.replace(" ", "")
        if not qc:
            return [], note, 0
        want = None
        if market:
            m = market.upper()
            want = {m} if m in MARKETS else (set(KR_MARKETS) if m == "KR" else set(US_MARKETS) if m == "US" else set())
        scored = []
        for r in rows:
            if want is not None and r["m"] not in want:
                continue
            sym = r["s"].casefold()
            name = r["n"].casefold().replace(" ", "")
            if sym == qc:
                score = 0
            elif name == qc:
                score = 1
            elif name.startswith(qc) or sym.startswith(qc):
                score = 2
            elif qc in name:
                score = 3
            else:
                continue
            scored.append((score, 0 if r["c"] else 1, len(name), r["s"], r))
        scored.sort(key=lambda x: x[:4])
        return [x[4] for x in scored[:limit]], note, len(scored)


def country_label(market):
    return {"KR": "국내", "US": "미국"}.get(country_of(market), "")
