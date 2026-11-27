"""토스증권 Open API 클라이언트.

- 액세스 토큰은 클라이언트 하나에 하나만 유효하다(새로 받으면 앞의 것은 401 token-revoked). 그래서 프로세스 하나가
  토큰 하나를 메모리에 쥐고 재사용한다. 다시 받는 것은 401 expired-token·token-revoked이거나 만료가 가까울 때뿐이고,
  받는 동안은 잠금을 쥐어 여러 스레드가 서로의 토큰을 끊지 않게 한다.
- 속도 제한은 API 그룹별 토큰 버킷으로 지킨다. 429를 받으면 Retry-After(5초까지)만큼 기다려 한 번 더 보내고,
  또 429면 AddonError("rate_limited")다.
- 오류는 AddonError(TossApiError)로 바꾼다. 인증·허용 IP 문제는 `status`로 관리 화면에 알린다.
- 금액은 글(Decimal 문자열)로만 다룬다. 이 모듈은 값을 해석하지 않고 JSON을 그대로 돌려준다.
"""

import json
import threading
import time
from datetime import datetime, timedelta, timezone

from lucia_addon import AddonError

BASE_URL = "https://openapi.tossinvest.com"
KST = timezone(timedelta(hours=9))

# 초당 요청 한도(클라이언트 × 그룹). 출처: openapi-docs/overview.md "Rate Limits".
RATE_LIMITS = {
    "AUTH": 5,
    "ACCOUNT": 1,
    "ASSET": 5,
    "TRANSACTION": 5,
    "STOCK": 5,
    "STOCK_ALL": 1,
    "MARKET_INFO": 3,
    "MARKET_DATA": 15,
    "MARKET_DATA_CHART": 20,
    "ORDER": 10,
    "ORDER_HISTORY": 5,
    "ORDER_INFO": 6,
    "CONDITIONAL_ORDER": 5,
    "CONDITIONAL_ORDER_HISTORY": 10,
}

RETRY_AFTER_CAP = 5.0

MSG_IP_NOT_ALLOWED = (
    "허용 IP가 아니다(403 ip-not-allowed). WTS 설정 › Open API › 허용 IP 관리에 집 공인 IPv4를 넣는다"
)

# 오류 코드별 한 줄 안내(출처: overview.md 에러 응답). 서버가 준 message는 뒤에 덧붙인다.
HINTS = {
    "invalid-request": "요청이 올바르지 않다",
    "confirm-high-value-required": "1억 원 이상 주문은 고액 확인이 필요하다",
    "account-header-required": "계좌 헤더가 빠졌다",
    "unsupported-market": "이 API는 국내 종목만 지원한다",
    "invalid-token": "토큰이 유효하지 않다",
    "expired-token": "토큰이 만료됐다",
    "token-revoked": "같은 앱 키로 새 토큰이 발급돼 이전 토큰이 끊겼다",
    "login-user-not-found": "토큰에 대응하는 로그인 정보를 찾지 못했다",
    "edge-blocked": "토스 앞단이 요청을 막았다",
    "ip-not-allowed": MSG_IP_NOT_ALLOWED,
    "forbidden": "권한이 부족하다",
    "stock-not-found": "종목을 찾지 못했다",
    "exchange-rate-not-found": "환율 정보를 찾지 못했다",
    "account-not-found": "계좌를 찾지 못했다(설정의 계좌 번호를 확인한다)",
    "order-not-found": "주문을 찾지 못했다",
    "conditional-order-not-found": "조건 주문을 찾지 못했다",
    "request-in-progress": "같은 주문 요청이 아직 처리 중이다",
    "already-filled": "이미 체결된 주문이다",
    "already-canceled": "이미 취소된 주문이다",
    "already-modified": "이미 정정된 주문이다",
    "already-rejected": "이미 거부된 주문이다",
    "already-processing": "같은 주문의 정정·취소가 이미 처리 중이다",
    "opposite-pending-order-exists": "같은 종목에 반대 방향 미체결 주문이 있다(국내)",
    "unsupported-content-type": "지원하지 않는 Content-Type이다",
    "insufficient-buying-power": "주문 가능 금액이 부족하다",
    "order-hours-closed": "지금은 주문을 받을 수 없는 시간이다",
    "stock-restricted": "거래가 제한된 종목이다",
    "price-out-of-range": "주문 가격이 상·하한가 범위를 벗어났다",
    "order-type-not-allowed": "지금은 쓸 수 없는 호가 유형이다",
    "prerequisite-required": "토스 앱에서 사전 요건(약관 동의·교육 이수·위험 고지)을 마쳐야 한다",
    "market-not-supported-for-stock": "이 종목은 요청한 시장에서 거래할 수 없다",
    "investor-exchange-not-integrated": "투자자지시 거래소 설정이 통합(SOR)이 아니다",
    "amount-order-outside-regular-hours": "금액 주문은 미국 정규장(마감 1시간 전까지)에만 가능하다",
    "fractional-quantity-outside-regular-hours": "소수점 수량 주문은 미국 정규장(마감 1시간 전까지)에만 가능하다",
    "modify-restricted": "이 주문은 정정할 수 없다",
    "cancel-restricted": "이 주문은 취소할 수 없다",
    "insufficient-sellable-quantity": "판매 가능 수량이 부족하다",
    "order-limit-exceeded": "토스의 주문 설정 한도를 넘었다",
    "duplicate-conditional-order": "같은 종목에 이미 그룹 조건 주문(OCO·OTO)이 있다",
    "condition-already-met": "설정한 가격이 이미 조건을 채웠다",
    "idempotency-key-conflict": "같은 clientOrderId로 내용이 다른 요청이 이미 있다",
    "account-restricted": "계좌 상태가 이 주문을 허용하지 않는다",
    "max-order-amount-exceeded": "주문 금액이 최대 주문가능금액(30억 원)을 넘었다",
    "internal-error": "토스 서버에 일시 장애가 있다",
    "maintenance": "토스 시스템 점검 중이다",
}


class TossApiError(AddonError):
    """토스가 돌려준 오류(또는 응답 해석 실패). status는 HTTP 상태, toss_code는 토스의 오류 코드."""

    def __init__(self, status, toss_code, message, request_id=None):
        code = "rate_limited" if status == 429 else str(toss_code).replace("-", "_")
        super().__init__(code, message)
        self.status = status
        self.toss_code = toss_code
        self.request_id = request_id

    @property
    def transient(self):
        """같은 요청을 그대로 다시 보내도 되는(서버 쪽 일시 장애) 오류인가."""
        return self.status >= 500


def now_kst():
    return datetime.now(KST)


class RateLimiter:
    """그룹별 토큰 버킷. 기다릴 시간을 계산해 돌려주고(자는 것은 부른 쪽), 토큰은 미리 잡아 둬 동시 호출이 줄을 선다."""

    def __init__(self, clock=time.monotonic, wall=now_kst):
        self._clock = clock
        self._wall = wall
        self._lock = threading.Lock()
        self._buckets = {}

    def limit(self, group):
        rate = RATE_LIMITS.get(group, 1)
        if group == "ORDER_INFO":
            now = self._wall()
            if now.hour == 9 and now.minute < 10:  # 09:00~09:10 KST는 절반
                rate = 3
        return rate

    def reserve(self, group):
        """토큰 하나를 잡고 기다려야 할 초를 돌려준다(0이면 바로)."""
        rate = self.limit(group)
        with self._lock:
            now = self._clock()
            tokens, last = self._buckets.get(group, (float(rate), now))
            tokens = min(float(rate), tokens + (now - last) * rate)
            tokens -= 1.0
            self._buckets[group] = (tokens, now)
            return 0.0 if tokens >= 0 else -tokens / rate

    def penalize(self, group):
        """429를 받았다: 버킷을 비운 것으로 본다."""
        with self._lock:
            now = self._clock()
            tokens, _ = self._buckets.get(group, (0.0, now))
            self._buckets[group] = (min(tokens, 0.0), now)


def _header(resp, name):
    low = name.lower()
    for k, v in (resp.headers or {}).items():
        if k.lower() == low:
            return v
    return None


def _retry_after(resp):
    raw = _header(resp, "Retry-After")
    try:
        sec = float(raw)
    except (TypeError, ValueError):
        sec = 1.0  # 미확인: Retry-After가 초 정수라고 문서에 있다(날짜 꼴은 받지 않는다고 보고 1초로 둔다)
    return max(0.0, min(sec, RETRY_AFTER_CAP))


def parse_error(resp):
    """(code, message, request_id). 토스 envelope·OAuth2 꼴·JSON이 아닌 응답을 모두 받는다."""
    request_id = _header(resp, "X-Request-Id")
    try:
        body = json.loads(resp.body.decode("utf-8")) if resp.body else None
    except (ValueError, UnicodeDecodeError):
        body = None
    if isinstance(body, dict):
        err = body.get("error")
        if isinstance(err, dict):  # {"error": {"requestId", "code", "message", "data"}}
            msg = str(err.get("message") or "")
            data = err.get("data")
            if isinstance(data, dict) and data:
                hint = ", ".join("%s=%s" % (k, data[k]) for k in ("field", "allowedValues", "allowedConditions") if k in data)
                if hint:
                    msg = (msg + " [" + hint + "]").strip()
            return str(err.get("code") or "http-%d" % resp.status), msg, err.get("requestId") or request_id
        if isinstance(err, str):  # OAuth2: {"error": "invalid_client", "error_description": "..."}
            return err, str(body.get("error_description") or ""), request_id
    snippet = resp.body[:200].decode("utf-8", "replace").strip() if resp.body else ""
    return "http-%d" % resp.status, snippet, request_id


class TossClient:
    """토큰 하나·속도 제한·오류 번역을 맡는 얇은 요청기. 스레드 안전하다."""

    def __init__(self, base_url, http, client_id, client_secret, *, sleep=time.sleep, clock=time.monotonic,
                 wall=now_kst, status=None, timeout=20, token_margin=600):
        self.base_url = base_url.rstrip("/")
        self.http = http
        self._client_id = client_id
        self._client_secret = client_secret
        self._sleep = sleep
        self._clock = clock
        self._status_fn = status
        self.timeout = timeout
        self._margin = token_margin
        self._limiter = RateLimiter(clock, wall)
        self._lock = threading.Lock()  # 토큰을 받고 바꾸는 동안 쥔다
        self._token = None
        self._expires_at = 0.0
        self._ttl = 0.0
        self._acct_lock = threading.Lock()
        self._default_account = None
        self._last_status = None
        self._last_status_at = 0.0
        self.token_issues = 0  # 시험·점검용: 토큰을 받은 횟수

    # ── 상태 알림 ─────────────────────────────────────────

    def _report(self, auth, detail):
        if self._status_fn is None:
            return
        now = self._clock()
        key = (auth, detail)
        if key == self._last_status and now - self._last_status_at < 300:
            return
        self._last_status, self._last_status_at = key, now
        try:
            self._status_fn(auth, detail)
        except Exception:  # noqa: BLE001 — 상태 알림 실패가 호출을 깨뜨리지 않게
            pass

    def _wait(self, group):
        sec = self._limiter.reserve(group)
        if sec > 0:
            self._sleep(sec)

    # ── 토큰 ──────────────────────────────────────────────

    def _issue_token_locked(self):
        """토큰을 받는다(잠금을 쥔 채 부른다)."""
        for attempt in (0, 1):
            self._wait("AUTH")
            resp = self.http.request(
                "POST", self.base_url + "/oauth2/token",
                form={"grant_type": "client_credentials", "client_id": self._client_id,
                      "client_secret": self._client_secret},
                headers={"Accept": "application/json"}, timeout=self.timeout)
            if resp.status == 429 and attempt == 0:
                self._limiter.penalize("AUTH")
                self._sleep(_retry_after(resp))
                continue
            break
        if resp.status == 200:
            try:
                body = resp.json()
                token = body["access_token"]
                ttl = float(body.get("expires_in") or 3600)
            except (ValueError, KeyError, TypeError):
                raise AddonError("bad_response", "토큰 응답을 읽지 못했다") from None
            self._token = token
            self._ttl = ttl
            self._expires_at = self._clock() + ttl
            self.token_issues += 1
            return
        self._token = None
        code, message, request_id = parse_error(resp)
        suffix = (" " + message) if message else ""
        if code in ("access_denied", "ip-not-allowed"):  # 토큰 발급은 허용 IP가 아니면 OAuth2 꼴 access_denied(403)로 답한다
            self._report("failing", MSG_IP_NOT_ALLOWED)
            raise TossApiError(403, "ip-not-allowed", MSG_IP_NOT_ALLOWED, request_id)
        if resp.status == 429:
            raise TossApiError(429, "rate-limit-exceeded", "토큰 발급 요청이 너무 잦다", request_id)
        if resp.status == 403:  # edge-blocked(형식이 어긋난 키 값) 또는 프록시의 거절: 허용 IP 문제로 단정하지 않는다
            detail = ("토큰 요청이 거부됐다(403 %s).%s 앱 키·시크릿에 다른 문자열이 섞이지 않았는지, 출구 프록시가 막은 것은 "
                      "아닌지 확인한다" % (code, suffix))
            self._report("failing", detail)
            raise TossApiError(403, code, detail, request_id)
        if resp.status in (400, 401) or code in ("invalid_client", "invalid_request"):
            detail = "앱 키·시크릿이 맞지 않는다(%s).%s 관리 화면 › 애드온에서 값을 다시 넣는다" % (code, suffix)
            self._report("failing", detail)
            raise TossApiError(resp.status, "bad-credentials", detail, request_id)
        detail = "토큰을 받지 못했다(%d %s).%s" % (resp.status, code, suffix)
        self._report("failing", detail)
        raise TossApiError(resp.status, code, detail, request_id)

    def _current_token(self):
        with self._lock:
            margin = min(self._margin, self._ttl / 2)
            if self._token is None or self._clock() >= self._expires_at - margin:
                self._issue_token_locked()
            return self._token

    def _refresh_after_401(self, failed):
        """실패한 토큰이 아직 현재 토큰일 때만 새로 받는다(다른 스레드가 이미 바꿨으면 그것을 쓴다)."""
        with self._lock:
            if self._token == failed or self._token is None:
                self._issue_token_locked()

    # ── 요청 ──────────────────────────────────────────────

    def _to_error(self, resp):
        code, message, request_id = parse_error(resp)
        st = resp.status
        if st == 403 and code == "ip-not-allowed":
            self._report("failing", MSG_IP_NOT_ALLOWED)
            return TossApiError(st, code, MSG_IP_NOT_ALLOWED, request_id)
        if st == 401:
            if code == "token-revoked":
                detail = ("토큰이 계속 끊긴다(token-revoked). 같은 앱 키로 토큰을 받는 다른 프로그램이 없는지 확인한다")
            else:
                detail = "토큰이 거부됐다(401 %s). 앱 키·시크릿을 확인한다" % code
            self._report("failing", detail)
            return TossApiError(st, code, detail, request_id)
        if st == 429:
            return TossApiError(st, code, "요청이 너무 잦아 한도(초당 요청 수)에 걸렸다. 잠시 뒤 다시 한다", request_id)
        hint = HINTS.get(code)
        text = "%s(%d %s)" % (hint, st, code) if hint else "토스 API 오류(%d %s)" % (st, code)
        if message and (not hint or message not in text):
            text += ": " + message
        if request_id:
            text += " [요청 ID %s]" % request_id
        return TossApiError(st, code, text, request_id)

    def request(self, method, path, *, group, params=None, body=None, account=None, timeout=None):
        """요청 하나. 성공이면 응답의 result(204·빈 본문이면 None)를 돌려준다. 연결 실패는 AddonError("network")."""
        retried_401 = False
        retried_429 = False
        while True:
            token = self._current_token()
            self._wait(group)
            headers = {"Authorization": "Bearer " + token, "Accept": "application/json"}
            if account is not None:
                headers["X-Tossinvest-Account"] = str(account)
            kw = {"params": params, "headers": headers, "timeout": timeout or self.timeout}
            if body is not None:
                kw["json_body"] = body
            resp = self.http.request(method, self.base_url + path, **kw)
            if 200 <= resp.status < 300:
                self._report("ok", "정상")
                return self._result(resp)
            code, _, _ = parse_error(resp)
            if resp.status == 401 and code in ("expired-token", "token-revoked") and not retried_401:
                retried_401 = True
                self._refresh_after_401(token)
                continue
            if resp.status == 429 and not retried_429:
                retried_429 = True
                self._limiter.penalize(group)
                self._sleep(_retry_after(resp))
                continue
            raise self._to_error(resp)

    @staticmethod
    def _result(resp):
        if resp.status == 204 or not resp.body:
            return None
        try:
            body = resp.json()
        except ValueError:
            raise AddonError("bad_response", "토스 응답이 JSON이 아니다") from None
        if isinstance(body, dict) and "result" in body:
            return body["result"]
        return body

    def get(self, path, group, params=None, account=None, timeout=None):
        return self.request("GET", path, group=group, params=params, account=account, timeout=timeout)

    def post(self, path, group, body, account=None, timeout=None):
        return self.request("POST", path, group=group, body=body, account=account, timeout=timeout)

    def delete(self, path, group, account=None, timeout=None):
        return self.request("DELETE", path, group=group, account=account, timeout=timeout)

    # ── 계좌 ──────────────────────────────────────────────

    def account_seq(self, configured=""):
        """설정의 accountSeq, 비었으면 계좌 목록의 첫 계좌(한 번만 받아 둔다)."""
        configured = str(configured or "").strip()
        if configured:
            if not configured.isdigit():
                raise AddonError("bad_settings", "설정의 계좌 번호(accountSeq)는 숫자여야 한다: toss.accounts로 확인한다")
            return configured
        with self._acct_lock:
            if self._default_account is None:
                accounts = self.get("/api/v1/accounts", "ACCOUNT")
                if not accounts:
                    raise AddonError("no_account", "토스 계좌가 없다(종합매매 계좌만 지원한다)")
                self._default_account = str(accounts[0]["accountSeq"])
            return self._default_account

    def forget_account(self):
        with self._acct_lock:
            self._default_account = None
