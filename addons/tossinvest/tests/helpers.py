"""시험 보조: 가짜 서버 + 실제 SDK의 Http(urllib)로 붙는 클라이언트, 자지 않는 sleep, 시각 고정."""

import os
import warnings
from datetime import datetime

from lucia_addon import Http

from toss.client import KST, TossClient

# SDK의 Http가 오류 응답(HTTPError)을 닫지 않아 시험에서 나는 경고는 끈다(시험 대상이 아니다).
warnings.simplefilter("ignore", ResourceWarning)


class FakeClock:
    """monotonic 시계와 sleep을 대신한다: sleep은 시계만 앞으로 돌리고 기록한다."""

    def __init__(self, start=1000.0):
        self.now = start
        self.sleeps = []

    def monotonic(self):
        return self.now

    def sleep(self, sec):
        self.sleeps.append(sec)
        self.now += sec

    def advance(self, sec):
        self.now += sec


def wall_at(hour, minute=0):
    return lambda: datetime(2026, 11, 27, hour, minute, tzinfo=KST)


class StatusLog:
    def __init__(self):
        self.items = []

    def __call__(self, auth, detail=""):
        self.items.append((auth, detail))

    @property
    def last(self):
        return self.items[-1] if self.items else None


def make_client(fake, clock=None, status=None, wall=None, **kw):
    clock = clock or FakeClock()
    status = status if status is not None else StatusLog()
    args = dict(sleep=clock.sleep, clock=clock.monotonic, status=status, timeout=kw.pop("timeout", 5))
    if wall is not None:
        args["wall"] = wall
    args.update(kw)
    secret = args.pop("client_secret", fake.client_secret)
    client = TossClient(fake.url, Http(None), fake.client_id, secret, **args)
    return client, clock, status


class Env:
    """Service 하나와 그것이 쓰는 것들(가짜 서버, 설정 dict, 시계, 임시 디렉터리)."""

    def __init__(self, svc, fake, settings, clock, status, tmp, now_box):
        self.svc, self.fake, self.settings, self.clock, self.status, self.tmp, self.now_box = (
            svc, fake, settings, clock, status, tmp, now_box)

    def path(self, *parts):
        return os.path.join(self.tmp, *parts)


# 루시아 원금 상한은 시험에서 사실상 무제한(1000억)으로 둔다: 원금 계정 시험(test_book*.py)만 따로 정한다.
DEFAULT_SETTINGS = {"account_seq": "", "max_order_krw": "1000000", "daily_max_krw": "3000000", "markets": "KR,US",
                    "allow_market_orders": False, "allow_high_value": False, "lucia_principal_krw": "100000000000"}


def make_service(fake, tmp, timeout=5, **overrides):
    from toss.tools import Service

    client, clock, status = make_client(fake, timeout=timeout)
    settings = dict(DEFAULT_SETTINGS, **overrides)
    now_box = {"now": datetime(2026, 11, 27, 10, 0, tzinfo=KST)}
    svc = Service(client, lambda: settings, lambda *p: os.path.join(tmp, *p), now=lambda: now_box["now"], sleep=clock.sleep)
    return Env(svc, fake, settings, clock, status, tmp, now_box)


class Ctx:
    """SDK Context 대용: 실행 단계의 승인 id."""

    def __init__(self, action=None, autonomous=False):
        self.action = action
        self.initiator = "human"
        self.autonomous = autonomous  # 카드 없이(자율) 도는 호출
